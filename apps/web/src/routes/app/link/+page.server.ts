import { error, fail, redirect } from '@sveltejs/kit';
import { BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { approveLink, pendingLink } from '#lib/server/brush-library.js';
import type { Actions, PageServerLoad } from './$types';

export const load: PageServerLoad = ({ url, locals }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	const code = url.searchParams.get('code') ?? '';
	if (!locals.user) redirect(303, `/login?next=${encodeURIComponent(`/app/link?code=${code}`)}`);
	return { code, link: pendingLink(getDb(), code) };
};

export const actions: Actions = {
	default: async ({ url, locals }) => {
		if (!locals.user) return fail(401);
		const ok = approveLink(getDb(), url.searchParams.get('code') ?? '', locals.user.id);
		return ok
			? { linked: true }
			: fail(400, { message: 'That code has run out. Start again in the app.' });
	}
};
