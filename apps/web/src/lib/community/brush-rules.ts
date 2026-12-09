/**
 * Community brushes: the rules every upload follows (S21-T01, ADR-0018).
 *
 * Shared by the rules page, the licence picker on the upload form, and the server's
 * moderation (strikes). Creators own their brushes; Krayumi only hosts them.
 */

/** The licences a creator can give downloaders. The creator must pick one; none is preset. */
export const BRUSH_LICENCES = [
	{
		id: 'personal',
		name: 'Personal use',
		short: 'For your own art, not for money.',
		allows: ['Use it in your own drawings and paintings', 'Post that art online'],
		forbids: [
			'Sell art made with it, or use it in paid work',
			'Share, sell or re-upload the brush files'
		]
	},
	{
		id: 'commercial',
		name: 'Personal and commercial use',
		short: 'For any art, including art you sell.',
		allows: [
			'Use it in your own drawings and paintings',
			'Sell that art: prints, client work, merchandise, books, games'
		],
		forbids: ['Share, sell or re-upload the brush files']
	},
	{
		id: 'cc0',
		name: 'Free for anything (CC0)',
		short: 'No limits: the creator gives up their rights.',
		allows: [
			'Use it for anything, paid or not',
			'Change it, share it, re-upload it, even sell it',
			'No credit needed (though it is kind)'
		],
		forbids: []
	}
] as const;

export type BrushLicence = (typeof BRUSH_LICENCES)[number]['id'];

export const isBrushLicence = (v: unknown): v is BrushLicence =>
	BRUSH_LICENCES.some((l) => l.id === v);

export const licenceById = (id: BrushLicence) => BRUSH_LICENCES.find((l) => l.id === id)!;

/** What can't be uploaded. `severity` sets the strike a breach earns. */
export const BANNED = [
	{
		id: 'stolen',
		what: "Brushes that aren't yours",
		detail:
			"Paid packs from shops or other artists, brushes from other apps' bundled sets, or anyone else's brushes without their written permission. CC0 brushes are fine if you say where they came from.",
		severity: 'normal'
	},
	{
		id: 'ai-made',
		what: 'Brushes made by AI',
		detail:
			'Tips, grains and textures must be made by a person, by hand or from your own photos. No AI-generated pictures.',
		severity: 'normal'
	},
	{
		id: 'spam',
		what: 'Spam and fake packs',
		detail:
			'Empty or broken packs, the same pack uploaded again and again, adverts, or names and descriptions that mislead.',
		severity: 'normal'
	},
	{
		id: 'malware',
		what: 'Viruses and harmful files',
		detail:
			'Every upload is scanned. A file the virus scanner flags is refused, and the account gets a strike, so scan your own computer if it happens.',
		severity: 'severe'
	},
	{
		id: 'sexual',
		what: 'Sexual or graphic pictures',
		detail:
			'No nudity, sexual content or gore in brush tips, grains, previews, names or descriptions.',
		severity: 'severe'
	},
	{
		id: 'hate',
		what: 'Hate and harassment',
		detail: 'Nothing that attacks people for who they are, and nothing aimed at a real person.',
		severity: 'severe'
	},
	{
		id: 'csam',
		what: 'Any sexual content involving children',
		detail:
			'The account is closed at once, the material is kept as evidence, and it is reported to the authorities.',
		severity: 'illegal'
	}
] as const;

export type Severity = (typeof BANNED)[number]['severity'];
export type BannedId = (typeof BANNED)[number]['id'];

/** Points a strike adds. An `illegal` strike closes the account whatever the count. */
export const STRIKE_POINTS: Record<Exclude<Severity, 'illegal'>, number> = { normal: 1, severe: 2 };

/** Strikes stop counting after this long (an `illegal` one never does). */
export const STRIKE_LIFETIME_MS = 365 * 24 * 60 * 60 * 1000;

const DAY = 24 * 60 * 60 * 1000;

/** The ladder: what each total of live points means. Pauses run from the latest strike. */
export const LADDER = [
	{ points: 1, state: 'warned', pauseDays: 0, says: 'A warning. Nothing else changes.' },
	{ points: 2, state: 'paused', pauseDays: 7, says: 'No uploads for 7 days.' },
	{ points: 3, state: 'paused', pauseDays: 30, says: 'No uploads for 30 days.' },
	{ points: 4, state: 'banned', pauseDays: 0, says: 'No more uploads, ever.' }
] as const;

export interface Strike {
	severity: Severity;
	/** when it was given, ms since epoch */
	at: number;
}

export type Standing =
	| { state: 'ok'; points: 0 }
	| { state: 'warned'; points: number }
	| { state: 'paused'; points: number; until: number }
	| { state: 'banned'; points: number }
	| { state: 'closed' };

/**
 * Where an account stands after its strikes, at `now`.
 *
 * - any `illegal` strike → `closed` (the whole account, for good);
 * - otherwise live points (strikes younger than a year) pick a rung of the ladder;
 * - a pause that has run out leaves the account `warned`.
 */
export function standing(strikes: readonly Strike[], now: number): Standing {
	if (strikes.some((s) => s.severity === 'illegal')) return { state: 'closed' };
	const live = strikes.filter((s) => now - s.at < STRIKE_LIFETIME_MS && s.at <= now);
	const points = live.reduce(
		(n, s) => n + STRIKE_POINTS[s.severity as Exclude<Severity, 'illegal'>],
		0
	);
	if (points === 0) return { state: 'ok', points: 0 };
	const rung = [...LADDER].reverse().find((r) => points >= r.points)!;
	if (rung.state === 'banned') return { state: 'banned', points };
	if (rung.state === 'paused') {
		const latest = Math.max(...live.map((s) => s.at));
		const until = latest + rung.pauseDays * DAY;
		if (now < until) return { state: 'paused', points, until };
	}
	return { state: 'warned', points };
}

/** True when the account may upload brushes now. */
export const mayUpload = (s: Standing) => s.state === 'ok' || s.state === 'warned';

/**
 * Upload limits (S21-T08, decided by the owner 2026-12-09): counted in packs and bytes.
 * A pack is one uploaded file. Until subscriptions exist (S17-T01) everyone is on `free`.
 */
export const BRUSH_LIMITS = {
	free: {
		packs: 15,
		brushesPerPack: 50,
		bytes: 50_000_000,
		packsPerDay: 3,
		uploadBytes: 20_000_000
	},
	subscriber: {
		packs: 250,
		brushesPerPack: 100,
		bytes: 1_000_000_000,
		packsPerDay: 20,
		uploadBytes: 50_000_000
	}
} as const;

export type BrushTier = keyof typeof BRUSH_LIMITS;
