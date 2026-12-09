import { error, fail } from '@sveltejs/kit';
import { BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import {
	REPORT_REASONS,
	packPage,
	reportPack,
	type ReportReason
} from '#lib/server/brush-publish.js';
import { RateLimiter } from '#lib/server/ratelimit.js';
import { isFavourite, setFavourite } from '#lib/server/brush-library.js';
import { removePack } from '#lib/server/brush-removal.js';
import { redirect } from '@sveltejs/kit';
import type { Actions, PageServerLoad } from './$types';

/** 30 reports a day per account. */
const reportsByUser = new RateLimiter(30, (24 * 3600_000) / 30);

export const load: PageServerLoad = async ({ params, locals }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	const db = getDb();
	const pack = packPage(db, params.id, locals.user?.id ?? null);
	if (!pack) error(404, 'Not found');
	const store = getBrushStore();
	const urls = new Map(store.packFiles(pack.id).map((f) => [f.path, f.url]));
	// each brush's name, stroke picture (#757) and tip picture, from the pack's own manifest
	const previews = store.packPreviews(pack.id);
	let brushes: { name: string; tip: string | null; preview: string | null }[] = [];
	const manifest = await store.readPackFile(pack.id, 'pack.json');
	if (manifest) {
		const m = JSON.parse(new TextDecoder().decode(manifest)) as {
			brushes: { name: string; tip?: string; texture?: { tip?: string } }[];
		};
		brushes = m.brushes.map((b, i) => {
			const tip = b.tip ?? b.texture?.tip;
			return {
				name: b.name,
				tip: tip ? (urls.get(tip) ?? null) : null,
				preview: previews.get(i) ?? null
			};
		});
	}
	const favourite = locals.user ? isFavourite(db, locals.user.id, pack.id) : false;
	return { pack, brushes, reasons: REPORT_REASONS, signedIn: !!locals.user, favourite };
};

export const actions: Actions = {
	remove: async ({ request, params, locals }) => {
		if (!locals.user) return fail(401, { message: 'Sign in first.' });
		const db = getDb();
		const own = db
			.prepare('SELECT 1 FROM brush_packs WHERE id = ? AND owner_id = ?')
			.get(params.id, locals.user.id);
		if (!own) return fail(403, { message: 'Only its creator can remove a pack.' });
		if ((await request.formData()).get('sure') !== 'on')
			return fail(400, { removeMessage: 'Tick the box to confirm.' });
		removePack(db, getBrushStore(), params.id, 'creator');
		redirect(303, '/brushes/library?removed=1');
	},
	favourite: async ({ request, params, locals }) => {
		if (!locals.user) return fail(401, { message: 'Sign in to keep favourites.' });
		const on = (await request.formData()).get('on') === '1';
		setFavourite(getDb(), locals.user.id, params.id, on);
		return { favourited: on };
	},
	report: async ({ request, params, locals }) => {
		if (!locals.user) return fail(401, { message: 'Sign in to report a pack.' });
		if (!locals.user.emailVerified)
			return fail(403, {
				message: 'Confirm your email first (your account page sends the link again).'
			});
		if (!reportsByUser.take(locals.user.id))
			return fail(429, { message: 'Too many reports. Try again later.' });
		const reason = String((await request.formData()).get('reason') ?? '') as ReportReason;
		if (!REPORT_REASONS.includes(reason)) return fail(400, { message: 'Choose what’s wrong.' });
		const r = reportPack(getDb(), locals.user.id, params.id, reason);
		if (!r) return fail(400, { message: 'You can’t report this pack.' });
		if (r.urgent)
			await getBrushStore()
				.guard.notify?.(
					`URGENT: a brush pack was reported as child abuse and is hidden. Review it: /admin/brushes (pack ${params.id}).`
				)
				.catch(() => undefined);
		return { reported: true };
	}
};
