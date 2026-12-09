/**
 * Publishing community brushes, the owner's review queue, and reports (S21-T09, ADR-0018).
 *
 * After an upload passes every check (the upload endpoint), its creator sends the pack's
 * details: name, description, tags, licence ({@link cleanDetails}). Then:
 *
 * - it is **published at once**, unless
 * - it was **held**: the NSFW guard flagged a picture (a `brush_holds` row already), or it's
 *   one of the account's **first 3 packs**. A held upload waits with its details for the
 *   owner, who approves (published) or refuses (deleted, optionally with a strike).
 *
 * Publishing converts the quarantined original again in the locked-down converter (the same
 * file gives the same pack) and checks the result again, so only fresh, checked files are
 * ever published.
 *
 * **Reports:** anyone signed in can report a pack once. Three reports from different people
 * hide it; a report of child abuse hides it at once and tells the owner. The owner restores it
 * (reports cleared) or takes it down (deleted, the creator gets a strike).
 */
import type { DB } from './db';
import type { BrushStore } from './brush-store/store';
import { CONVERT_TIMEOUT_MS, convertUpload } from './brush-convert';
import { checkPack } from './pack-check';
import { addStrike } from './takedown';
import { removePack } from './brush-removal';
import { logAction } from './brush-watch';
import { listing, siteSigner, type ListedFile } from './pack-sign';
import {
	BANNED,
	BRUSH_LIMITS,
	isBrushLicence,
	type BrushLicence,
	type BrushTier,
	type Severity
} from '../community/brush-rules';
import { checkTags, checkText } from '../community/text-check';

/** An account's packs held for review until it has this many published. */
export const FIRST_HELD = 3;
/** Reports from different people that hide a pack (ADR-0006). */
export const REPORTS_TO_HIDE = 3;
/** What a report can say. A report of child abuse hides the pack at once. */
export const REPORT_REASONS = [
	'stolen',
	'ai-made',
	'spam',
	'sexual',
	'hate',
	'csam',
	'other'
] as const;
export type ReportReason = (typeof REPORT_REASONS)[number];

export interface PackDetails {
	name: string;
	description: string;
	tags: string[];
	licence: BrushLicence;
}

/** A pack's details, checked against the community text rules. */
export function cleanDetails(
	raw: unknown
): { ok: true; details: PackDetails } | { ok: false; message: string } {
	const o = (raw ?? {}) as Record<string, unknown>;
	const str = (v: unknown) => (typeof v === 'string' ? v.trim() : '');
	const name = str(o.name).replace(/\s+/g, ' ');
	const description = str(o.description);
	const problem =
		checkText(name, 'name', { required: true }) ?? checkText(description, 'description');
	if (problem) return { ok: false, message: problem.message };
	const rawTags = Array.isArray(o.tags)
		? o.tags.filter((t): t is string => typeof t === 'string')
		: str(o.tags).split(',');
	const tags = checkTags(rawTags);
	if (!('tags' in tags)) return { ok: false, message: tags.message };
	if (!isBrushLicence(o.licence))
		return { ok: false, message: 'Choose what people may do with your brushes (a licence).' };
	return { ok: true, details: { name, description, tags: tags.tags, licence: o.licence } };
}

interface UploadRow {
	id: string;
	user_id: string | null;
	filename: string;
	status: string;
	details: string | null;
}

const uploadOf = (db: DB, id: string) =>
	db
		.prepare('SELECT id, user_id, filename, status, details FROM brush_uploads WHERE id = ?')
		.get(id) as UploadRow | undefined;

export type Submitted =
	| { status: 'published'; packId: string }
	| { status: 'review'; reason: string }
	| { status: 'refused'; message: string };

/** The creator's details for their checked upload: published, or held for review. */
export async function submitDetails(
	db: DB,
	store: BrushStore,
	bin: string,
	userId: string,
	uploadId: string,
	details: PackDetails,
	tier: BrushTier
): Promise<Submitted> {
	const up = uploadOf(db, uploadId);
	if (!up || up.user_id !== userId || up.status !== 'quarantined')
		return { status: 'refused', message: 'That upload isn’t waiting for its details.' };
	if (up.details) return { status: 'refused', message: 'That upload already has its details.' };
	db.prepare('UPDATE brush_uploads SET details = ? WHERE id = ?').run(
		JSON.stringify(details),
		uploadId
	);
	const hold = db.prepare('SELECT reason FROM brush_holds WHERE upload_id = ?').get(uploadId) as
		{ reason: string } | undefined;
	if (hold) return { status: 'review', reason: hold.reason };
	const published = (
		db.prepare('SELECT COUNT(*) AS n FROM brush_packs WHERE owner_id = ?').get(userId) as {
			n: number;
		}
	).n;
	if (published < FIRST_HELD) {
		db.prepare('INSERT INTO brush_holds (upload_id, reason, created_at) VALUES (?, ?, ?)').run(
			uploadId,
			'first uploads',
			Date.now()
		);
		return { status: 'review', reason: 'first uploads' };
	}
	return publishUpload(db, store, bin, uploadId, tier);
}

/** Converts the quarantined original again, checks it, and publishes it with its details. */
export async function publishUpload(
	db: DB,
	store: BrushStore,
	bin: string,
	uploadId: string,
	tier: BrushTier
): Promise<Submitted> {
	const up = uploadOf(db, uploadId);
	if (!up?.user_id || up.status !== 'quarantined' || !up.details)
		return { status: 'refused', message: 'That upload can’t be published.' };
	const details = JSON.parse(up.details) as PackDetails;
	const original = await store.readQuarantined(uploadId);
	if (!original)
		return { status: 'refused', message: 'The upload has expired. Please upload it again.' };
	const max = BRUSH_LIMITS[tier].brushesPerPack;
	// (each brush's stroke picture too, for its page: #757)
	const converted = await convertUpload(
		bin,
		up.filename,
		original,
		max + 1,
		CONVERT_TIMEOUT_MS,
		true
	);
	if (!converted.ok) return { status: 'refused', message: converted.message };
	const pack = converted.pack;
	if (pack.names.length > max || checkPack(pack.files, max))
		return { status: 'refused', message: 'This file couldn’t be read safely, so it was refused.' };
	// signed, or not published (S21-T12)
	const signer = siteSigner();
	if (!signer)
		return {
			status: 'refused',
			message: 'Packs can’t be published right now. Please try again later.'
		};
	const packId = await store.publishPack({
		ownerId: up.user_id,
		name: details.name,
		licence: details.licence,
		brushes: pack.names.length,
		files: pack.files,
		uploadId,
		previews: pack.previews
	});
	const files = db
		.prepare(
			'SELECT f.path, b.hash AS sha256, b.bytes FROM brush_pack_files f JOIN brush_blobs b ON b.hash = f.hash WHERE f.pack_id = ?'
		)
		.all(packId) as ListedFile[];
	db.prepare(
		'UPDATE brush_packs SET description = ?, tags = ?, upload_id = ?, signature = ?, key_id = ? WHERE id = ?'
	).run(
		details.description,
		JSON.stringify(details.tags),
		uploadId,
		signer.sign(listing(packId, files)),
		signer.keyId,
		packId
	);
	db.prepare('DELETE FROM brush_holds WHERE upload_id = ?').run(uploadId);
	return { status: 'published', packId };
}

/** The owner refuses a held upload: its file goes; a strike for the creator if it broke a rule. */
export async function refuseUpload(
	db: DB,
	store: BrushStore,
	uploadId: string,
	strike: Severity | null,
	reason: string
): Promise<void> {
	const up = uploadOf(db, uploadId);
	await store.refuseUpload(uploadId);
	db.prepare('DELETE FROM brush_holds WHERE upload_id = ?').run(uploadId);
	if (strike && up?.user_id) addStrike(db, up.user_id, strike, reason);
}

/** A report; returns whether the pack is now hidden. Nobody reports their own pack twice. */
export function reportPack(
	db: DB,
	reporterId: string,
	packId: string,
	reason: ReportReason,
	now = Date.now()
): { hidden: boolean; urgent: boolean } | null {
	const pack = db.prepare('SELECT owner_id, status FROM brush_packs WHERE id = ?').get(packId) as
		{ owner_id: string; status: string } | undefined;
	if (!pack || pack.owner_id === reporterId) return null;
	db.prepare(
		'INSERT OR IGNORE INTO brush_reports (reporter_id, pack_id, reason, created_at) VALUES (?, ?, ?, ?)'
	).run(reporterId, packId, reason, now);
	const reports = (
		db.prepare('SELECT COUNT(*) AS n FROM brush_reports WHERE pack_id = ?').get(packId) as {
			n: number;
		}
	).n;
	const urgent = reason === 'csam';
	const hide = urgent || reports >= REPORTS_TO_HIDE;
	if (hide && pack.status !== 'hidden') {
		db.prepare("UPDATE brush_packs SET status = 'hidden' WHERE id = ?").run(packId);
		logAction(
			db,
			'reports',
			'hide',
			`pack:${packId}`,
			urgent ? 'reported as child abuse: hidden at once' : `${reports} reports`,
			now
		);
	}
	return { hidden: hide, urgent };
}

/** The owner puts a reported pack back: reports cleared, shown again. */
export function restorePack(db: DB, packId: string): void {
	db.transaction(() => {
		db.prepare('DELETE FROM brush_reports WHERE pack_id = ?').run(packId);
		db.prepare("UPDATE brush_packs SET status = 'live' WHERE id = ?").run(packId);
	})();
}

/** The owner takes a pack down for breaking a rule: deleted, its creator gets a strike. */
export function takeDownPack(db: DB, store: BrushStore, packId: string, rule: string): boolean {
	const pack = db.prepare('SELECT owner_id, name FROM brush_packs WHERE id = ?').get(packId) as
		{ owner_id: string; name: string } | undefined;
	if (!pack) return false;
	const severity = (BANNED.find((b) => b.id === rule)?.severity ?? 'normal') as Severity;
	removePack(db, store, packId, 'krayumi');
	addStrike(db, pack.owner_id, severity, `pack "${pack.name}" taken down: ${rule}`);
	return true;
}

/** What the owner's review screen lists. */
export function reviewQueue(db: DB) {
	const held = db
		.prepare(
			`SELECT u.id, u.filename, u.created_at, u.details, h.reason, us.email, us.name AS creator
			 FROM brush_holds h JOIN brush_uploads u ON u.id = h.upload_id
			 LEFT JOIN users us ON us.id = u.user_id
			 WHERE u.status = 'quarantined' ORDER BY u.created_at`
		)
		.all() as {
		id: string;
		filename: string;
		created_at: number;
		details: string | null;
		reason: string;
		email: string | null;
		creator: string;
	}[];
	const reported = db
		.prepare(
			`SELECT p.id, p.name, p.status, us.email, us.name AS creator,
				COUNT(r.pack_id) AS reports, GROUP_CONCAT(DISTINCT r.reason) AS reasons
			 FROM brush_packs p JOIN brush_reports r ON r.pack_id = p.id
			 LEFT JOIN users us ON us.id = p.owner_id
			 GROUP BY p.id ORDER BY p.status = 'hidden' DESC, reports DESC`
		)
		.all() as {
		id: string;
		name: string;
		status: string;
		email: string | null;
		creator: string;
		reports: number;
		reasons: string;
	}[];
	const takedowns = db
		.prepare(
			"SELECT id, name, email, role, brush, original, details, created_at FROM takedown_requests WHERE status = 'open' ORDER BY created_at"
		)
		.all() as {
		id: string;
		name: string;
		email: string;
		role: string;
		brush: string;
		original: string;
		details: string;
		created_at: number;
	}[];
	return {
		held: held.map((h) => ({
			...h,
			details: h.details ? (JSON.parse(h.details) as PackDetails) : null
		})),
		reported,
		takedowns
	};
}

/** A takedown request handled: the pack removed (with a strike) or the request turned down. */
export function closeTakedown(db: DB, id: string, outcome: 'removed' | 'rejected'): void {
	db.prepare("UPDATE takedown_requests SET status = ? WHERE id = ? AND status = 'open'").run(
		outcome,
		id
	);
}

/** Live packs, newest first, for the brushes page. */
export function livePacks(db: DB, limit = 60) {
	return db
		.prepare(
			`SELECT p.id, p.name, p.licence, p.brushes, p.tags, p.created_at, us.name AS creator
			 FROM brush_packs p LEFT JOIN users us ON us.id = p.owner_id
			 WHERE p.status = 'live' ORDER BY p.created_at DESC LIMIT ?`
		)
		.all(limit) as {
		id: string;
		name: string;
		licence: BrushLicence;
		brushes: number;
		tags: string;
		created_at: number;
		creator: string;
	}[];
}

/** One pack for its page; null when it doesn't exist or is hidden (its creator still sees it). */
export function packPage(db: DB, packId: string, viewerId: string | null) {
	const p = db
		.prepare(
			`SELECT p.*, us.name AS creator, us.donate_url FROM brush_packs p
			 LEFT JOIN users us ON us.id = p.owner_id WHERE p.id = ?`
		)
		.get(packId) as
		| {
				id: string;
				owner_id: string;
				name: string;
				licence: BrushLicence;
				brushes: number;
				bytes: number;
				description: string;
				tags: string;
				status: string;
				created_at: number;
				creator: string;
				donate_url: string | null;
		  }
		| undefined;
	if (!p || (p.status !== 'live' && p.owner_id !== viewerId)) return null;
	return { ...p, tags: JSON.parse(p.tags) as string[], mine: p.owner_id === viewerId };
}
