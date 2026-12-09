/**
 * Brushes that follow the account (S21-T10, ADR-0018): the packs a person published and the
 * community packs they favourited, listed for the website and for the desktop app.
 *
 * Only the list belongs to the account; each pack's files exist once (S21-T02), named by
 * their SHA-256, so the app downloads each once and checks what it got.
 *
 * **Linking the app** (no password ever typed into it):
 * 1. the app asks for a link ({@link startLink}): a short code to show, and a secret of its
 *    own to ask with;
 * 2. the person opens krayumi.com/app/link?code=… signed in, sees the app's name, and
 *    approves ({@link approveLink});
 * 3. the app asks with its secret ({@link pollLink}) and gets a token, once. The token is
 *    stored as its hash only, like sessions; the account page lists linked apps and unlinks
 *    them ({@link revokeAppToken}). Codes run out after 10 minutes.
 */
import { createHash, randomBytes } from 'node:crypto';
import type { DB } from './db';
import type { BrushStore, FileKind } from './brush-store/store';
import type { BrushLicence } from '../community/brush-rules';
import { isClosed } from './csam';
import { removedFor } from './brush-removal';

export const LINK_MINUTES = 10;
/** Code letters: no 0/O, 1/I/L, so it reads aloud and types cleanly. */
const CODE_ALPHABET = 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';

const hash = (s: string) => createHash('sha256').update(s).digest('hex');

// ── favourites ────────────────────────────────────────────────────────────────────────

/** Favourites a pack (or un-favourites it); returns whether it's a favourite now. Only live
 * packs can be favourited. */
export function setFavourite(
	db: DB,
	userId: string,
	packId: string,
	on: boolean,
	now = Date.now()
) {
	if (!on) {
		db.prepare('DELETE FROM brush_favourites WHERE user_id = ? AND pack_id = ?').run(
			userId,
			packId
		);
		return false;
	}
	const live = db.prepare("SELECT 1 FROM brush_packs WHERE id = ? AND status = 'live'").get(packId);
	if (!live) return false;
	db.prepare(
		'INSERT OR IGNORE INTO brush_favourites (user_id, pack_id, created_at) VALUES (?, ?, ?)'
	).run(userId, packId, now);
	return true;
}

export function isFavourite(db: DB, userId: string, packId: string): boolean {
	return !!db
		.prepare('SELECT 1 FROM brush_favourites WHERE user_id = ? AND pack_id = ?')
		.get(userId, packId);
}

// ── the library ───────────────────────────────────────────────────────────────────────

export interface LibraryPack {
	id: string;
	name: string;
	creator: string;
	licence: BrushLicence;
	brushes: number;
	/** live, or hidden while it's reviewed (still in its creator's own library) */
	status: string;
	updatedAt: number;
	/** the site's signature over the pack's listing (S21-T12, lib/server/pack-sign.ts) */
	signature: string | null;
	keyId: string | null;
	files: { path: string; url: string; sha256: string; bytes: number }[];
}

/** The account's library: packs it published, and live packs it favourited. A pack that's
 * gone (removed by its creator or taken down) is simply not listed: the app drops it. */
export function library(db: DB, store: BrushStore, userId: string) {
	const rows = (sql: string) =>
		db.prepare(sql).all(userId) as {
			id: string;
			name: string;
			creator: string;
			licence: BrushLicence;
			brushes: number;
			status: string;
			created_at: number;
			signature: string | null;
			key_id: string | null;
		}[];
	const withFiles = (p: ReturnType<typeof rows>[number]): LibraryPack => ({
		id: p.id,
		name: p.name,
		creator: p.creator || 'a Krayumi artist',
		licence: p.licence,
		brushes: p.brushes,
		status: p.status,
		updatedAt: p.created_at,
		signature: p.signature,
		keyId: p.key_id,
		files: (
			db
				.prepare(
					'SELECT f.path, b.hash, b.ext, b.bytes FROM brush_pack_files f JOIN brush_blobs b ON b.hash = f.hash WHERE f.pack_id = ? ORDER BY f.path'
				)
				.all(p.id) as { path: string; hash: string; ext: FileKind; bytes: number }[]
		).map((f) => ({ path: f.path, url: store.url(f.hash, f.ext), sha256: f.hash, bytes: f.bytes }))
	});
	const select = `SELECT p.id, p.name, us.name AS creator, p.licence, p.brushes, p.status, p.created_at, p.signature, p.key_id
		FROM brush_packs p LEFT JOIN users us ON us.id = p.owner_id`;
	return {
		/** favourites removed lately (by their creator, or taken down): the app drops them */
		removed: removedFor(db, userId),
		published: rows(`${select} WHERE p.owner_id = ? ORDER BY p.created_at DESC`).map(withFiles),
		favourites: rows(
			`${select} JOIN brush_favourites f ON f.pack_id = p.id
			 WHERE f.user_id = ? AND p.status = 'live' ORDER BY f.created_at DESC`
		).map(withFiles)
	};
}

// ── linking the desktop app ───────────────────────────────────────────────────────────

function code(): string {
	const b = randomBytes(8);
	const c = [...b].map((x) => CODE_ALPHABET[x % CODE_ALPHABET.length]).join('');
	return `${c.slice(0, 4)}-${c.slice(4)}`;
}

/** The app starts a link: the code it shows (and opens the website with), and its secret. */
export function startLink(db: DB, name: string, now = Date.now()) {
	db.prepare('DELETE FROM app_links WHERE created_at < ?').run(now - LINK_MINUTES * 60_000);
	const poll = randomBytes(32).toString('base64url');
	const c = code();
	db.prepare(
		'INSERT INTO app_links (code, poll_hash, name, user_id, created_at) VALUES (?, ?, ?, NULL, ?)'
	).run(c, hash(poll), cleanAppName(name), now);
	return { code: c, poll, expiresIn: LINK_MINUTES * 60 };
}

export function cleanAppName(name: string): string {
	const n = name
		// eslint-disable-next-line no-control-regex
		.replace(/[\u0000-\u001f\u007f]/g, ' ')
		.replace(/\s+/g, ' ')
		.trim()
		.slice(0, 60);
	return n || 'Krayumi app';
}

/** The link waiting under `code`, for the approval page; null when unknown or run out. */
export function pendingLink(db: DB, c: string, now = Date.now()) {
	const row = db
		.prepare('SELECT name, user_id, created_at FROM app_links WHERE code = ?')
		.get(c.trim().toUpperCase()) as
		{ name: string; user_id: string | null; created_at: number } | undefined;
	if (!row || now - row.created_at > LINK_MINUTES * 60_000) return null;
	return { name: row.name, approved: !!row.user_id };
}

/** The signed-in person approves the app under `code`. */
export function approveLink(db: DB, c: string, userId: string, now = Date.now()): boolean {
	return (
		db
			.prepare(
				'UPDATE app_links SET user_id = ? WHERE code = ? AND user_id IS NULL AND created_at >= ?'
			)
			.run(userId, c.trim().toUpperCase(), now - LINK_MINUTES * 60_000).changes > 0
	);
}

export type PollResult =
	{ state: 'pending' } | { state: 'expired' } | { state: 'linked'; token: string };

/** The app asks with its secret: still waiting, run out, or linked (its token, given once). */
export function pollLink(db: DB, poll: string, now = Date.now()): PollResult {
	const row = db
		.prepare('SELECT code, name, user_id, created_at FROM app_links WHERE poll_hash = ?')
		.get(hash(poll)) as
		{ code: string; name: string; user_id: string | null; created_at: number } | undefined;
	if (!row || now - row.created_at > LINK_MINUTES * 60_000) return { state: 'expired' };
	if (!row.user_id) return { state: 'pending' };
	const token = randomBytes(32).toString('base64url');
	db.transaction(() => {
		db.prepare('DELETE FROM app_links WHERE code = ?').run(row.code);
		db.prepare(
			'INSERT INTO app_tokens (id, user_id, name, created_at, last_used_at) VALUES (?, ?, ?, ?, NULL)'
		).run(hash(token), row.user_id, row.name, now);
	})();
	return { state: 'linked', token };
}

/** The account behind an app's `Authorization: Bearer <token>`, or null. */
export function appTokenUser(db: DB, header: string | null, now = Date.now()): string | null {
	const m = /^Bearer ([A-Za-z0-9_-]{20,100})$/.exec(header ?? '');
	if (!m) return null;
	const id = hash(m[1]);
	const row = db.prepare('SELECT user_id FROM app_tokens WHERE id = ?').get(id) as
		{ user_id: string } | undefined;
	if (!row || isClosed(db, row.user_id)) return null;
	db.prepare('UPDATE app_tokens SET last_used_at = ? WHERE id = ?').run(now, id);
	return row.user_id;
}

export function appTokens(db: DB, userId: string) {
	return db
		.prepare(
			'SELECT id, name, created_at, last_used_at FROM app_tokens WHERE user_id = ? ORDER BY created_at DESC'
		)
		.all(userId) as { id: string; name: string; created_at: number; last_used_at: number | null }[];
}

export function revokeAppToken(db: DB, userId: string, id: string): boolean {
	return (
		db.prepare('DELETE FROM app_tokens WHERE id = ? AND user_id = ?').run(id, userId).changes > 0
	);
}
