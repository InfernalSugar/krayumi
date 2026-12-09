/**
 * Watching community brushes (S21-T13, ADR-0018): upload volume with alarms on spikes, and a
 * log of every moderation action.
 *
 * - **Volume:** every upload try is counted ({@link recordAttempt}), refused ones too (a
 *   flood of bad files is the trouble worth seeing). {@link checkSpikes}, run after each try,
 *   tells the owner when the whole site or one account passes its hourly line: once an hour
 *   for each. Tries older than 14 days are dropped.
 * - **The log** ({@link logAction}): who (the owner by email, a creator, `reports`, `system`),
 *   what, to what, when and why. It names things by id and has no foreign keys, so it
 *   outlives what it names. The owner reads it on /admin/brushes.
 */
import type { DB } from './db';

const HOUR = 3600_000;
const DAY = 24 * HOUR;

export type Actor = 'system' | 'reports' | `owner:${string}` | `creator:${string}`;

export function logAction(
	db: DB,
	actor: Actor,
	action: string,
	target: string,
	reason = '',
	now = Date.now()
): void {
	db.prepare(
		'INSERT INTO moderation_log (at, actor, action, target, reason) VALUES (?, ?, ?, ?, ?)'
	).run(now, actor, action, target, reason.slice(0, 500));
}

export function readLog(db: DB, limit = 50, before?: number) {
	return db
		.prepare(
			`SELECT id, at, actor, action, target, reason FROM moderation_log
			 ${before ? 'WHERE id < ?' : ''} ORDER BY id DESC LIMIT ?`
		)
		.all(...(before ? [before, limit] : [limit])) as {
		id: number;
		at: number;
		actor: string;
		action: string;
		target: string;
		reason: string;
	}[];
}

export function recordAttempt(db: DB, userId: string, now = Date.now()): void {
	db.prepare('INSERT INTO brush_attempts (user_id, at) VALUES (?, ?)').run(userId, now);
}

/** Tries and accepted uploads in the last hour and day, and the busiest accounts today. */
export function volume(db: DB, now = Date.now()) {
	const tries = (since: number) =>
		(
			db.prepare('SELECT COUNT(*) AS n FROM brush_attempts WHERE at > ?').get(since) as {
				n: number;
			}
		).n;
	const accepted = (since: number) =>
		(
			db.prepare('SELECT COUNT(*) AS n FROM brush_uploads WHERE created_at > ?').get(since) as {
				n: number;
			}
		).n;
	const busiest = db
		.prepare(
			`SELECT a.user_id, us.email, COUNT(*) AS tries FROM brush_attempts a
			 LEFT JOIN users us ON us.id = a.user_id
			 WHERE a.at > ? GROUP BY a.user_id ORDER BY tries DESC LIMIT 5`
		)
		.all(now - DAY) as { user_id: string; email: string | null; tries: number }[];
	return {
		hour: { tries: tries(now - HOUR), accepted: accepted(now - HOUR) },
		day: { tries: tries(now - DAY), accepted: accepted(now - DAY) },
		busiest
	};
}

export interface SpikeLines {
	/** upload tries in an hour, the whole site */
	siteHour: number;
	/** upload tries in an hour, one account */
	accountHour: number;
}

/** Each spike: the site's, or an account's. Each is told once an hour; returns what's new. */
export async function checkSpikes(
	db: DB,
	lines: SpikeLines,
	notify: ((text: string) => Promise<void>) | undefined,
	now = Date.now()
): Promise<string[]> {
	db.prepare('DELETE FROM brush_attempts WHERE at < ?').run(now - 14 * DAY);
	const bucket = Math.floor(now / HOUR);
	const found: { key: string; text: string; target: string }[] = [];
	const site = (
		db.prepare('SELECT COUNT(*) AS n FROM brush_attempts WHERE at > ?').get(now - HOUR) as {
			n: number;
		}
	).n;
	if (site >= lines.siteHour)
		found.push({
			key: `spike:site:${bucket}`,
			target: 'site',
			text: `${site} brush upload tries in the last hour (the alarm is at ${lines.siteHour}). If it looks like an attack, pause uploads: node apps/web/scripts/brush-uploads.mjs pause`
		});
	const accounts = db
		.prepare(
			`SELECT a.user_id, us.email, COUNT(*) AS n FROM brush_attempts a LEFT JOIN users us ON us.id = a.user_id
			 WHERE a.at > ? GROUP BY a.user_id HAVING n >= ?`
		)
		.all(now - HOUR, lines.accountHour) as { user_id: string; email: string | null; n: number }[];
	for (const a of accounts)
		found.push({
			key: `spike:user:${a.user_id}:${bucket}`,
			target: `user:${a.user_id}`,
			text: `One account (${a.email ?? a.user_id}) tried ${a.n} brush uploads in the last hour (the alarm is at ${lines.accountHour}).`
		});
	const told: string[] = [];
	for (const f of found) {
		const fresh =
			db
				.prepare('INSERT OR IGNORE INTO site_flags (key, value, updated_at) VALUES (?, ?, ?)')
				.run(f.key, '1', now).changes > 0;
		if (!fresh) continue;
		logAction(db, 'system', 'alarm', f.target, f.text, now);
		await notify?.(`Brush uploads: ${f.text}`).catch(() => undefined);
		told.push(f.text);
	}
	// (old alarms' marks go)
	db.prepare("DELETE FROM site_flags WHERE key LIKE 'spike:%' AND updated_at < ?").run(now - DAY);
	return told;
}
