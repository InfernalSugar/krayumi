/**
 * Community-brush upload limits (S21-T08, ADR-0018), counted in packs and bytes:
 *
 * | | Free | Subscriber |
 * |---|---|---|
 * | packs | 15 | 250 |
 * | brushes in a pack | 50 | 100 |
 * | space | 50 MB | 1 GB |
 * | new packs a day | 3 | 20 |
 *
 * (`BRUSH_LIMITS` in lib/community/brush-rules.ts.) An upload waiting for its checks counts
 * as a pack already, so nobody can queue past the limits. "A day" is the last 24 hours.
 *
 * Nothing is ever deleted to enforce them: when a subscription ends, the account keeps every
 * pack and just can't add more until it's back under the free limits.
 */
import type { DB } from './db';
import { BRUSH_LIMITS, type BrushTier } from '../community/brush-rules';

const DAY = 24 * 60 * 60 * 1000;

/** What an account uses now. */
export interface QuotaUse {
	/** published packs and uploads waiting for their checks */
	packs: number;
	/** their converted packs' bytes */
	bytes: number;
	/** new packs in the last 24 hours */
	today: number;
	/** when the oldest of today's runs out (the next one's free then) */
	todayFreesAt: number | null;
}

/** The account's tier. Subscriptions come with S17-T01; until then everyone is free. */
export function tierOf(db: DB, userId: string): BrushTier {
	void db; // (read once subscriptions exist)
	void userId;
	return 'free';
}

export function quotaUse(db: DB, userId: string, now = Date.now()): QuotaUse {
	const published = db
		.prepare(
			'SELECT COUNT(*) AS n, COALESCE(SUM(bytes), 0) AS b FROM brush_packs WHERE owner_id = ?'
		)
		.get(userId) as { n: number; b: number };
	const waiting = db
		.prepare(
			"SELECT COUNT(*) AS n, COALESCE(SUM(pack_bytes), 0) AS b FROM brush_uploads WHERE user_id = ? AND status = 'quarantined'"
		)
		.get(userId) as { n: number; b: number };
	const day = db
		.prepare(
			"SELECT COUNT(*) AS n, MIN(created_at) AS oldest FROM brush_uploads WHERE user_id = ? AND created_at > ? AND status IN ('quarantined', 'published')"
		)
		.get(userId, now - DAY) as { n: number; oldest: number | null };
	return {
		packs: published.n + waiting.n,
		bytes: published.b + waiting.b,
		today: day.n,
		todayFreesAt: day.oldest === null ? null : day.oldest + DAY
	};
}

export type QuotaProblem = { code: string; message: string };

const mb = (n: number) => `${(n / 1e6).toFixed(n < 10e6 ? 1 : 0)} MB`;
const tierName = (t: BrushTier) => (t === 'free' ? 'a free account' : 'a subscription');
const when = (ms: number) => new Date(ms).toISOString().slice(0, 16).replace('T', ' ') + ' UTC';

/** Before any work: is there room for one more pack today? */
export function checkRoom(use: QuotaUse, tier: BrushTier): QuotaProblem | null {
	const l = BRUSH_LIMITS[tier];
	if (use.packs >= l.packs)
		return {
			code: 'quota-packs',
			message: `You have ${use.packs} packs, and ${tierName(tier)} can have ${l.packs}. Delete one to upload another.`
		};
	if (use.today >= l.packsPerDay)
		return {
			code: 'quota-daily',
			message: `You've uploaded ${use.today} packs in the last 24 hours, the most ${tierName(tier)} can. You can upload again at ${use.todayFreesAt ? when(use.todayFreesAt) : 'a later time'}.`
		};
	if (use.bytes >= l.bytes)
		return {
			code: 'quota-space',
			message: `Your packs use ${mb(use.bytes)} of ${mb(l.bytes)}. Delete one to upload another.`
		};
	return null;
}

/** Once converted: does this pack fit? */
export function checkPackFits(
	use: QuotaUse,
	tier: BrushTier,
	pack: { brushes: number; bytes: number }
): QuotaProblem | null {
	const l = BRUSH_LIMITS[tier];
	if (pack.brushes > l.brushesPerPack)
		return {
			code: 'quota-brushes',
			message: `This file has more than ${l.brushesPerPack} brushes, the most a pack can hold on ${tierName(tier)}. Split it into smaller files.`
		};
	const left = Math.max(0, l.bytes - use.bytes);
	if (pack.bytes > left)
		return {
			code: 'quota-space',
			message: `This pack needs ${mb(pack.bytes)}, and you have ${mb(left)} left of ${mb(l.bytes)}.`
		};
	return null;
}

/** For the account page and the upload's answer: what's used and what's left. */
export function quotaReport(use: QuotaUse, tier: BrushTier) {
	const l = BRUSH_LIMITS[tier];
	return {
		tier,
		packs: { used: use.packs, limit: l.packs },
		bytes: { used: use.bytes, limit: l.bytes },
		today: { used: use.today, limit: l.packsPerDay },
		brushesPerPack: l.brushesPerPack
	};
}
