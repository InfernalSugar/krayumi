/**
 * Child sexual abuse material (CSAM): matching uploads against known-abuse hash lists, and
 * what happens on a match (S21-T06, ADR-0018). See deploy/csam/README.md.
 *
 * **Matching.** CSAM_HASH_LIST names a file of known-abuse hashes (MD5, SHA-1 or SHA-256 in
 * hex, one a line; `#` comments), as shared by NCMEC and industry hash-sharing programmes.
 * Every upload is matched on its own hashes and on those of every file inside it (the
 * converter's scan, S21-T04). **Fail closed:** without a readable list, uploads are refused.
 * Perceptual matching (PhotoDNA, Thorn Safer) plugs in at {@link PictureMatcher} once the
 * owner is approved for one; until then Cloudflare's CSAM Scanning Tool watches everything
 * served from the public domain.
 *
 * **On a match** ({@link openCase}): the upload is blocked; the account is closed for good
 * (an `illegal` strike: no uploads, every session ended, no signing in again); the upload is
 * preserved, untouched, in the locked evidence store (never swept, never served); a case is
 * recorded with what a report needs (when, the account, its email, the address it came
 * from, the file's name, size and matching hash); the owner is told at once, with the case
 * id only. Nobody is shown the material: reporting it is the owner's (NCMEC CyberTipline
 * and local authorities; `scripts/csam-cases.mjs`).
 */
import { createHash, randomUUID } from 'node:crypto';
import { readFileSync, statSync } from 'node:fs';
import type { DB } from './db';
import type { ObjectStore } from './brush-store/objects';
import { invalidateUserSessions } from './auth';
import { addStrike } from './takedown';
import { logAction } from './brush-watch';

export type HashList = ReadonlySet<string>;

/** A list file's hashes; null when it can't be read (uploads then fail closed). */
export function parseHashList(text: string): Set<string> {
	const out = new Set<string>();
	for (const line of text.split(/\r?\n/)) {
		const h = line.replace(/#.*/, '').trim().toLowerCase();
		if (/^([0-9a-f]{32}|[0-9a-f]{40}|[0-9a-f]{64})$/.test(h)) out.add(h);
	}
	return out;
}

let cached: { path: string; mtime: number; list: Set<string> } | null = null;

/** The configured list, re-read when the file changes; null without a readable one. */
export function loadHashList(path: string | undefined): HashList | null {
	if (!path) return null;
	try {
		const mtime = statSync(path).mtimeMs;
		if (cached?.path !== path || cached.mtime !== mtime)
			cached = { path, mtime, list: parseHashList(readFileSync(path, 'utf8')) };
		return cached.list;
	} catch {
		return null;
	}
}

export interface Hashes {
	md5: string;
	sha1: string;
	sha256: string;
}

export function hashesOf(b: Uint8Array): Hashes {
	const h = (alg: string) => createHash(alg).update(b).digest('hex');
	return { md5: h('md5'), sha1: h('sha1'), sha256: h('sha256') };
}

/** The first hash of `files` on the list, or null. */
export function knownMatch(list: HashList, files: Hashes[]): string | null {
	for (const f of files)
		for (const h of [f.md5, f.sha1, f.sha256]) if (list.has(h.toLowerCase())) return h;
	return null;
}

/** A perceptual matching service (PhotoDNA, Thorn Safer): not wired until one is approved. */
export interface PictureMatcher {
	readonly name: string;
	/** a match's id, null when none; throws when the service can't answer (fail closed) */
	match(jpeg: Uint8Array): Promise<string | null>;
}

export interface CaseInput {
	userId: string;
	email: string;
	ip: string;
	filename: string;
	bytes: Uint8Array;
	matched: string;
}

/** Blocks, closes, preserves, records and tells (see the top of this file). Returns the case id. */
export async function openCase(
	db: DB,
	evidence: ObjectStore,
	c: CaseInput,
	notify?: (text: string) => Promise<void>,
	now = Date.now()
): Promise<string> {
	const id = randomUUID();
	const key = `cases/${id}/upload`;
	// (preserved first: if storing fails, the account is still closed below)
	let stored = true;
	try {
		await evidence.put(key, c.bytes, { contentType: 'application/octet-stream' });
	} catch (e) {
		stored = false;
		console.error(`CSAM case ${id}: evidence could not be stored:`, e);
	}
	db.transaction(() => {
		db.prepare(
			`INSERT INTO csam_cases (id, user_id, user_email, ip, filename, bytes, matched, evidence_key, created_at)
			 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`
		).run(
			id,
			c.userId,
			c.email,
			c.ip,
			c.filename.slice(0, 200),
			c.bytes.byteLength,
			c.matched,
			stored ? key : '',
			now
		);
		addStrike(db, c.userId, 'illegal', `known child-abuse material (case ${id})`, now);
		invalidateUserSessions(db, c.userId);
		logAction(db, 'system', 'case', `user:${c.userId}`, `known child-abuse match, case ${id}`, now);
		db.prepare('DELETE FROM app_tokens WHERE user_id = ?').run(c.userId);
	})();
	console.error(
		`CSAM case ${id} opened: account closed, evidence ${stored ? 'preserved' : 'NOT stored'}`
	);
	await notify?.(
		`URGENT: an upload matched known child-abuse material. The account is closed and the upload is preserved. Case ${id}: report it now (deploy/csam/README.md).`
	).catch(() => undefined);
	return id;
}

/** Closed for good: an `illegal` strike. Such accounts can't stay signed in. */
export function isClosed(db: DB, userId: string): boolean {
	return !!db
		.prepare("SELECT 1 FROM brush_strikes WHERE user_id = ? AND severity = 'illegal' LIMIT 1")
		.get(userId);
}

/** Keeps an upload back from publishing until a person has looked (NSFW guard hits). */
export function holdUpload(db: DB, uploadId: string, reason: string, now = Date.now()): void {
	db.prepare(
		'INSERT OR REPLACE INTO brush_holds (upload_id, reason, created_at) VALUES (?, ?, ?)'
	).run(uploadId, reason.slice(0, 200), now);
}
