/**
 * Copyright takedown requests for community brushes, and strikes (S21-T01, ADR-0018).
 *
 * - **Where:** /community/takedown (a form; no account needed, rights holders often have
 *   none). Each request is stored in `takedown_requests`, private: it holds the sender's
 *   name and email, so unlike bug reports it never goes to GitHub.
 * - **Telling the owner:** TAKEDOWN_NOTIFY_URL (when set) gets a small JSON POST naming the
 *   request's id, nothing the sender typed. The review screen comes with S21-T09.
 * - **Strikes:** `brush_strikes` records each rule breach against an account; where the
 *   account stands is `standing()` in lib/community/brush-rules.ts.
 */
import { randomUUID } from 'node:crypto';
import type { DB } from './db';
import { normaliseEmail, validEmail } from './auth';
import { RateLimiter } from './ratelimit';
import { standing, type Severity, type Standing, type Strike } from '../community/brush-rules';
import { logAction } from './brush-watch';

/** Longest fields accepted (characters). */
export const MAX_NAME = 120;
export const MAX_LINK = 500;
export const MAX_TEXT = 4000;

/** 5 requests per address a day. */
export const takedownsByIp = new RateLimiter(5, (24 * 60 * 60 * 1000) / 5);

export const ROLES = ['owner', 'agent'] as const;
export type Role = (typeof ROLES)[number];

export interface TakedownRequest {
	name: string;
	email: string;
	/** they own the work, or act for the owner */
	role: Role;
	/** the brush on Krayumi: a link or its name */
	brush: string;
	/** where the original is: a link or a description */
	original: string;
	details: string;
	/** typed full name, as a signature */
	signature: string;
}

export type Cleaned = { ok: true; request: TakedownRequest } | { ok: false; message: string };

/** A form checked and trimmed. Both statements must be ticked. */
export function cleanTakedown(f: FormData): Cleaned {
	const str = (k: string, max: number) =>
		String(f.get(k) ?? '')
			// eslint-disable-next-line no-control-regex
			.replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, '')
			.trim()
			.slice(0, max);
	const name = str('name', MAX_NAME).replace(/\s+/g, ' ');
	const email = normaliseEmail(str('email', 254));
	const role = str('role', 10) as Role;
	const brush = str('brush', MAX_LINK);
	const original = str('original', MAX_LINK);
	const details = str('details', MAX_TEXT);
	const signature = str('signature', MAX_NAME).replace(/\s+/g, ' ');
	if (name.length < 2) return { ok: false, message: 'Enter your full name.' };
	if (!validEmail(email)) return { ok: false, message: 'Enter a valid email address.' };
	if (!ROLES.includes(role))
		return { ok: false, message: 'Say whether you own the work or act for its owner.' };
	if (brush.length < 3) return { ok: false, message: 'Say which brush or pack on Krayumi.' };
	if (original.length < 3) return { ok: false, message: 'Say where your original work is.' };
	if (f.get('good_faith') !== 'on' || f.get('accurate') !== 'on')
		return { ok: false, message: 'Both statements must be ticked.' };
	if (signature.toLowerCase() !== name.toLowerCase())
		return { ok: false, message: 'Type your full name as your signature, the same as above.' };
	return { ok: true, request: { name, email, role, brush, original, details, signature } };
}

/** Stores a request; returns its id. */
export function saveTakedown(db: DB, r: TakedownRequest, now = Date.now()): string {
	const id = randomUUID();
	db.prepare(
		`INSERT INTO takedown_requests
			(id, name, email, role, brush, original, details, signature, status, created_at)
		 VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'open', ?)`
	).run(id, r.name, r.email, r.role, r.brush, r.original, r.details, r.signature, now);
	logAction(db, 'system', 'takedown-request', `takedown:${id}`, r.brush, now);
	return id;
}

/** Tells the owner a request came in (best effort: never fails the request). */
export async function notifyTakedown(
	url: string | undefined,
	id: string,
	fetcher: typeof fetch = fetch
): Promise<void> {
	if (!url) return;
	const text = `New brush takedown request ${id}`;
	try {
		await fetcher(url, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			body: JSON.stringify({ kind: 'takedown', id, text, content: text }),
			signal: AbortSignal.timeout(5000)
		});
	} catch {
		/* the request is stored either way */
	}
}

/** Records a strike against an account. */
export function addStrike(
	db: DB,
	userId: string,
	severity: Severity,
	reason: string,
	now = Date.now()
): void {
	db.prepare(
		'INSERT INTO brush_strikes (id, user_id, severity, reason, created_at) VALUES (?, ?, ?, ?, ?)'
	).run(randomUUID(), userId, severity, reason.slice(0, 500), now);
	// (every strike is in the moderation log, whoever gave it)
	logAction(db, 'system', 'strike', `user:${userId}`, `${severity}: ${reason}`, now);
}

/** Where an account stands now, from its strikes. */
export function standingOf(db: DB, userId: string, now = Date.now()): Standing {
	const rows = db
		.prepare('SELECT severity, created_at AS at FROM brush_strikes WHERE user_id = ?')
		.all(userId) as Strike[];
	return standing(rows, now);
}
