import { error, fail } from '@sveltejs/kit';
import { BRUSH_CONVERT_BIN } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { isAdmin } from '#lib/server/admin.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { converterPath, reviewPreviews } from '#lib/server/brush-convert.js';
import {
	closeTakedown,
	publishUpload,
	refuseUpload,
	restorePack,
	reviewQueue,
	takeDownPack
} from '#lib/server/brush-publish.js';
import { tierOf } from '#lib/server/brush-quota.js';
import { BANNED, type Severity } from '#lib/community/brush-rules.js';
import { logAction, readLog, volume } from '#lib/server/brush-watch.js';
import type { Actions, PageServerLoad } from './$types';

/** Held uploads shown at once, each with its blurred previews. */
const SHOWN = 20;

export const load: PageServerLoad = async ({ locals }) => {
	if (!isAdmin(locals.user)) error(404, 'Not found');
	const db = getDb();
	const store = getBrushStore();
	const q = reviewQueue(db);
	const bin = converterPath(BRUSH_CONVERT_BIN);
	// blurred in the locked-down converter: the clear pictures never reach this page
	const held = await Promise.all(
		q.held.slice(0, SHOWN).map(async (h) => {
			const original = await store.readQuarantined(h.id);
			const previews =
				bin && original ? ((await reviewPreviews(bin, h.filename, original)) ?? []) : [];
			return {
				...h,
				previews: previews.map((p) => `data:image/jpeg;base64,${Buffer.from(p).toString('base64')}`)
			};
		})
	);
	return {
		held,
		more: Math.max(0, q.held.length - SHOWN),
		reported: q.reported,
		takedowns: q.takedowns,
		volume: volume(db),
		log: readLog(db, 50),
		rules: BANNED.map((b) => ({ id: b.id, what: b.what }))
	};
};

const admin = (locals: App.Locals) => {
	if (!isAdmin(locals.user)) error(404, 'Not found');
	return locals.user!;
};
const field = async (request: Request, k: string) =>
	String((await request.clone().formData()).get(k) ?? '');

export const actions: Actions = {
	approve: async ({ request, locals }) => {
		const me = admin(locals);
		const id = await field(request, 'id');
		const bin = converterPath(BRUSH_CONVERT_BIN);
		if (!bin) return fail(503, { message: 'The converter isn’t available.' });
		const db = getDb();
		const owner = db.prepare('SELECT user_id FROM brush_uploads WHERE id = ?').get(id) as
			{ user_id: string | null } | undefined;
		const r = await publishUpload(db, getBrushStore(), bin, id, tierOf(db, owner?.user_id ?? ''));
		if (r.status !== 'published')
			return fail(400, { message: r.status === 'refused' ? r.message : 'Not published.' });
		logAction(db, `owner:${me.email}`, 'approve', `upload:${id}`, `published as pack:${r.packId}`);
		return { done: 'Published.' };
	},
	refuse: async ({ request, locals }) => {
		const me = admin(locals);
		const f = await request.formData();
		const id = String(f.get('id') ?? '');
		const rule = String(f.get('rule') ?? '');
		const banned = BANNED.find((b) => b.id === rule);
		await refuseUpload(
			getDb(),
			getBrushStore(),
			id,
			banned ? (banned.severity as Severity) : null,
			banned ? `upload refused in review: ${banned.id}` : 'refused in review'
		);
		logAction(
			getDb(),
			`owner:${me.email}`,
			'refuse',
			`upload:${id}`,
			banned?.id ?? 'no rule broken'
		);
		return { done: 'Refused.' };
	},
	restore: async ({ request, locals }) => {
		const me = admin(locals);
		const id = await field(request, 'id');
		restorePack(getDb(), id);
		logAction(getDb(), `owner:${me.email}`, 'restore', `pack:${id}`, 'reports cleared');
		return { done: 'Restored.' };
	},
	takedown: async ({ request, locals }) => {
		const me = admin(locals);
		const f = await request.formData();
		const id = String(f.get('id') ?? '');
		const rule = String(f.get('rule') ?? 'other');
		const ok = takeDownPack(getDb(), getBrushStore(), id, rule);
		if (ok) logAction(getDb(), `owner:${me.email}`, 'takedown', `pack:${id}`, rule);
		return ok ? { done: 'Taken down.' } : fail(404, { message: 'No such pack.' });
	},
	closeTakedown: async ({ request, locals }) => {
		const me = admin(locals);
		const f = await request.formData();
		const outcome = f.get('outcome') === 'removed' ? 'removed' : 'rejected';
		const id = String(f.get('id') ?? '');
		closeTakedown(getDb(), id, outcome);
		logAction(getDb(), `owner:${me.email}`, `takedown-${outcome}`, `takedown:${id}`);
		return { done: 'Takedown request closed.' };
	}
};
