/**
 * Community-brush storage and its cost guard (S21-T02, ADR-0018).
 *
 * Two buckets:
 *   quarantine (private)  uploads/<upload id>             an upload waiting for its checks
 *   published  (public)   blobs/<h0h1>/<sha256>.<ext>     a published file, stored once
 *
 * A published file's key is its content hash, so the same file is stored once however many
 * packs use it, and it never changes: the CDN may cache it for a year. Published files are
 * served from BRUSH_CDN_URL (the public bucket on a krayumi.com subdomain, behind
 * Cloudflare's cache). Usage per account is counted from the database, never from R2.
 *
 * The cost guard: a pause switch (by hand, or automatically past BRUSH_STORE_MAX_BYTES),
 * an alarm past BRUSH_STORE_ALERT_BYTES, quarantined uploads dropped after 7 days, and files
 * no pack uses any more deleted. `sweep()` runs every hour (hooks.server.ts).
 */
import { createHash, randomUUID } from 'node:crypto';
import type { DB } from '../db';
import type { ObjectStore, PutOptions } from './objects';
import type { BrushLicence } from '../../community/brush-rules';

export const QUARANTINE_DAYS = 7;
const DAY = 24 * 60 * 60 * 1000;

/** What a published file may be, and how it's served (fixed: never taken from the upload). */
export const FILE_KINDS = {
	myb: { contentType: 'application/octet-stream', contentDisposition: 'attachment' },
	png: { contentType: 'image/png' },
	json: { contentType: 'application/json', contentDisposition: 'attachment' }
} as const satisfies Record<string, Omit<PutOptions, 'cacheControl'>>;
export type FileKind = keyof typeof FILE_KINDS;

const IMMUTABLE = 'public, max-age=31536000, immutable';

export class UploadsPausedError extends Error {
	constructor(readonly reason: string) {
		super(`Uploads are paused: ${reason}`);
	}
}

export interface PackFile {
	/** its name inside the pack, e.g. "soft-charcoal.myb" (made by the converter) */
	path: string;
	kind: FileKind;
	bytes: Uint8Array;
}

export interface NewPack {
	ownerId: string;
	name: string;
	licence: BrushLicence;
	brushes: number;
	files: PackFile[];
	/** the quarantined upload it came from, dropped once published */
	uploadId?: string;
	/** each brush's stroke picture (PNG; null: none), shown on its page (#757) */
	previews?: (Uint8Array | null)[];
}

export interface Usage {
	packs: number;
	brushes: number;
	bytes: number;
}

export interface GuardConfig {
	/** past this total, the owner is told once (until it drops back under 90%) */
	alertBytes?: number;
	/** past this total, uploads pause by themselves */
	maxBytes?: number;
	/** a forced pause from the environment (BRUSH_UPLOADS_PAUSED) */
	forcePaused?: boolean;
	notify?: (text: string) => Promise<void>;
}

const sha256 = (b: Uint8Array) => createHash('sha256').update(b).digest('hex');
export const blobKey = (hash: string, ext: FileKind) => `blobs/${hash.slice(0, 2)}/${hash}.${ext}`;
const PATH_RE = /^[a-z0-9][a-z0-9._-]{0,80}$/;

export class BrushStore {
	/** publish and sweep take turns, so a sweep never deletes a file a publish is reusing */
	#lock: Promise<unknown> = Promise.resolve();

	constructor(
		readonly db: DB,
		readonly quarantine: ObjectStore,
		readonly published: ObjectStore,
		readonly cdnUrl: string,
		/** the locked store for preserved evidence (S21-T06): never swept, never served */
		readonly evidence: ObjectStore,
		readonly guard: GuardConfig = {}
	) {}

	#exclusive<T>(fn: () => Promise<T>): Promise<T> {
		const run = this.#lock.then(fn, fn);
		this.#lock = run.catch(() => undefined);
		return run;
	}

	// ── the pause switch ────────────────────────────────────────────────────────────────

	/** Why uploads are paused, or null when they're open. */
	pausedReason(): string | null {
		if (this.guard.forcePaused) return 'paused by the server settings';
		const row = this.db
			.prepare("SELECT value FROM site_flags WHERE key = 'uploads_paused'")
			.get() as { value: string } | undefined;
		if (row) return row.value || 'paused';
		if (this.guard.maxBytes && this.totalBytes() >= this.guard.maxBytes) return 'storage is full';
		return null;
	}

	setPaused(paused: boolean, reason = 'paused by the owner', now = Date.now()) {
		this.db
			.prepare(
				"INSERT INTO moderation_log (at, actor, action, target, reason) VALUES (?, 'system', ?, 'site', ?)"
			)
			.run(now, paused ? 'pause' : 'resume', paused ? reason : '');
		if (paused)
			this.db
				.prepare(
					"INSERT INTO site_flags (key, value, updated_at) VALUES ('uploads_paused', ?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
				)
				.run(reason, now);
		else this.db.prepare("DELETE FROM site_flags WHERE key = 'uploads_paused'").run();
	}

	// ── quarantine ──────────────────────────────────────────────────────────────────────

	/** Keeps an upload privately until its checks finish; returns its id. */
	async quarantineUpload(
		userId: string,
		filename: string,
		bytes: Uint8Array,
		now = Date.now(),
		/** its converted pack's size, counted against the account's space (S21-T08) */
		packBytes = 0
	): Promise<string> {
		const reason = this.pausedReason();
		if (reason) throw new UploadsPausedError(reason);
		const id = randomUUID();
		await this.quarantine.put(`uploads/${id}`, bytes, {
			contentType: 'application/octet-stream'
		});
		this.db
			.prepare(
				"INSERT INTO brush_uploads (id, user_id, filename, bytes, pack_bytes, status, created_at) VALUES (?, ?, ?, ?, ?, 'quarantined', ?)"
			)
			.run(id, userId, filename.slice(0, 200), bytes.byteLength, packBytes, now);
		return id;
	}

	readQuarantined(id: string): Promise<Uint8Array | null> {
		return this.quarantine.get(`uploads/${id}`);
	}

	/** An upload that failed a check: its file goes at once. */
	async refuseUpload(id: string): Promise<void> {
		await this.quarantine.delete(`uploads/${id}`);
		this.db.prepare("UPDATE brush_uploads SET status = 'refused' WHERE id = ?").run(id);
	}

	// ── published packs ─────────────────────────────────────────────────────────────────

	/** Publishes a checked pack: each file stored once by its hash; returns the pack's id. */
	publishPack(p: NewPack, now = Date.now()): Promise<string> {
		const seen = new Set<string>();
		for (const f of p.files) {
			if (!PATH_RE.test(f.path) || seen.has(f.path)) throw new Error(`bad file name: ${f.path}`);
			if (!(f.kind in FILE_KINDS)) throw new Error(`bad file kind: ${f.kind}`);
			seen.add(f.path);
		}
		return this.#exclusive(async () => {
			const files = p.files.map((f) => ({ ...f, hash: sha256(f.bytes) }));
			// (the site's own pictures: kept like the files, but not the pack's)
			const previews = (p.previews ?? [])
				.map((bytes, brush) => (bytes ? { brush, bytes, hash: sha256(bytes) } : null))
				.filter((x) => x !== null);
			const known = this.db.prepare('SELECT 1 FROM brush_blobs WHERE hash = ?');
			for (const f of [...files, ...previews.map((v) => ({ ...v, kind: 'png' as const }))])
				if (!known.get(f.hash))
					await this.published.put(blobKey(f.hash, f.kind), f.bytes, {
						...FILE_KINDS[f.kind],
						cacheControl: IMMUTABLE
					});
			const id = randomUUID();
			const total = files.reduce((n, f) => n + f.bytes.byteLength, 0);
			this.db.transaction(() => {
				this.db
					.prepare(
						'INSERT INTO brush_packs (id, owner_id, name, licence, brushes, bytes, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)'
					)
					.run(id, p.ownerId, p.name.slice(0, 120), p.licence, p.brushes, total, now);
				const blob = this.db.prepare(
					'INSERT OR IGNORE INTO brush_blobs (hash, ext, bytes, created_at) VALUES (?, ?, ?, ?)'
				);
				const link = this.db.prepare(
					'INSERT INTO brush_pack_files (pack_id, path, hash) VALUES (?, ?, ?)'
				);
				for (const f of files) {
					blob.run(f.hash, f.kind, f.bytes.byteLength, now);
					link.run(id, f.path, f.hash);
				}
				const preview = this.db.prepare(
					'INSERT INTO brush_pack_previews (pack_id, brush, hash) VALUES (?, ?, ?)'
				);
				for (const v of previews) {
					blob.run(v.hash, 'png', v.bytes.byteLength, now);
					preview.run(id, v.brush, v.hash);
				}
				if (p.uploadId)
					this.db
						.prepare("UPDATE brush_uploads SET status = 'published' WHERE id = ?")
						.run(p.uploadId);
			})();
			if (p.uploadId) await this.quarantine.delete(`uploads/${p.uploadId}`);
			return id;
		});
	}

	/** A pack's files with their public addresses. */
	packFiles(packId: string): { path: string; url: string; bytes: number }[] {
		const rows = this.db
			.prepare(
				'SELECT f.path, b.hash, b.ext, b.bytes FROM brush_pack_files f JOIN brush_blobs b ON b.hash = f.hash WHERE f.pack_id = ? ORDER BY f.path'
			)
			.all(packId) as { path: string; hash: string; ext: FileKind; bytes: number }[];
		return rows.map((r) => ({ path: r.path, url: this.url(r.hash, r.ext), bytes: r.bytes }));
	}

	/** A pack's stroke pictures' addresses, by brush (its place in pack.json). */
	packPreviews(packId: string): Map<number, string> {
		const rows = this.db
			.prepare('SELECT brush, hash FROM brush_pack_previews WHERE pack_id = ?')
			.all(packId) as { brush: number; hash: string }[];
		return new Map(rows.map((r) => [r.brush, this.url(r.hash, 'png')]));
	}

	/** One file of a pack, read back (e.g. its pack.json). */
	async readPackFile(packId: string, path: string): Promise<Uint8Array | null> {
		const row = this.db
			.prepare(
				'SELECT b.hash, b.ext FROM brush_pack_files f JOIN brush_blobs b ON b.hash = f.hash WHERE f.pack_id = ? AND f.path = ?'
			)
			.get(packId, path) as { hash: string; ext: FileKind } | undefined;
		return row ? this.published.get(blobKey(row.hash, row.ext)) : null;
	}

	url(hash: string, ext: FileKind): string {
		return `${this.cdnUrl.replace(/\/+$/, '')}/${blobKey(hash, ext)}`;
	}

	/** Removes a pack (its owner, or a takedown). Files no other pack uses go at the next sweep. */
	deletePack(packId: string): boolean {
		return this.db.prepare('DELETE FROM brush_packs WHERE id = ?').run(packId).changes > 0;
	}

	// ── usage ───────────────────────────────────────────────────────────────────────────

	usage(userId: string): Usage {
		return brushUsage(this.db, userId);
	}

	/** Everything stored: published files (once each) and uploads waiting in quarantine. */
	totalBytes(): number {
		const { n } = this.db
			.prepare(
				"SELECT (SELECT COALESCE(SUM(bytes), 0) FROM brush_blobs) + (SELECT COALESCE(SUM(bytes), 0) FROM brush_uploads WHERE status = 'quarantined') AS n"
			)
			.get() as { n: number };
		return n;
	}

	// ── the hourly sweep ────────────────────────────────────────────────────────────────

	/** Drops old quarantined uploads and unused files, then checks the alarm. */
	sweep(now = Date.now()): Promise<{ expired: number; orphans: number; alarm: boolean }> {
		return this.#exclusive(async () => {
			const old = this.db
				.prepare("SELECT id FROM brush_uploads WHERE status = 'quarantined' AND created_at < ?")
				.all(now - QUARANTINE_DAYS * DAY) as { id: string }[];
			for (const { id } of old) {
				await this.quarantine.delete(`uploads/${id}`);
				this.db.prepare("UPDATE brush_uploads SET status = 'expired' WHERE id = ?").run(id);
			}
			const orphans = this.db
				.prepare(
					'SELECT hash, ext FROM brush_blobs b WHERE NOT EXISTS (SELECT 1 FROM brush_pack_files f WHERE f.hash = b.hash) AND NOT EXISTS (SELECT 1 FROM brush_pack_previews v WHERE v.hash = b.hash)'
				)
				.all() as { hash: string; ext: FileKind }[];
			for (const o of orphans) {
				await this.published.delete(blobKey(o.hash, o.ext));
				this.db.prepare('DELETE FROM brush_blobs WHERE hash = ?').run(o.hash);
			}
			const alarm = await this.#checkAlarm(now);
			return { expired: old.length, orphans: orphans.length, alarm };
		});
	}

	/** Tells the owner once when storage passes the alert line; re-arms under 90% of it. */
	async #checkAlarm(now: number): Promise<boolean> {
		const line = this.guard.alertBytes;
		if (!line) return false;
		const total = this.totalBytes();
		const sent = this.db.prepare("SELECT 1 FROM site_flags WHERE key = 'storage_alarm'").get();
		if (total >= line && !sent) {
			this.db
				.prepare("INSERT INTO site_flags (key, value, updated_at) VALUES ('storage_alarm', ?, ?)")
				.run(String(total), now);
			const mb = (n: number) => `${Math.round(n / 1e6)} MB`;
			await this.guard
				.notify?.(`Community brush storage passed ${mb(line)}: ${mb(total)} stored.`)
				.catch(() => undefined);
			return true;
		}
		if (total < line * 0.9 && sent)
			this.db.prepare("DELETE FROM site_flags WHERE key = 'storage_alarm'").run();
		return false;
	}
}

/** An account's published packs, brushes and bytes (each pack's files counted in full). */
export function brushUsage(db: DB, userId: string): Usage {
	return db
		.prepare(
			'SELECT COUNT(*) AS packs, COALESCE(SUM(brushes), 0) AS brushes, COALESCE(SUM(bytes), 0) AS bytes FROM brush_packs WHERE owner_id = ?'
		)
		.get(userId) as Usage;
}
