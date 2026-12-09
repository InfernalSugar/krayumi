import { fail } from '@sveltejs/kit';
import { TAKEDOWN_NOTIFY_URL } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import {
	cleanTakedown,
	notifyTakedown,
	saveTakedown,
	takedownsByIp
} from '#lib/server/takedown.js';
import type { Actions } from './$types';

/** Fields sent back to the form after a refusal, so nothing typed is lost. */
const KEEP = ['name', 'email', 'role', 'brush', 'original', 'details', 'signature'] as const;

export const actions: Actions = {
	default: async ({ request, getClientAddress }) => {
		const f = await request.formData();
		const values = Object.fromEntries(KEEP.map((k) => [k, String(f.get(k) ?? '').slice(0, 4000)]));
		if (!takedownsByIp.take(getClientAddress()))
			return fail(429, {
				values,
				message: 'Too many requests from here today. Try again tomorrow.'
			});
		const c = cleanTakedown(f);
		if (!c.ok) return fail(400, { values, message: c.message });
		const id = saveTakedown(getDb(), c.request);
		await notifyTakedown(TAKEDOWN_NOTIFY_URL, id);
		return { sent: true, id };
	}
};
