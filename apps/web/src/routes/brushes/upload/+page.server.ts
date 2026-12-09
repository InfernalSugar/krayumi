import { error, redirect } from '@sveltejs/kit';
import { BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { quotaReport, quotaUse, tierOf } from '#lib/server/brush-quota.js';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = ({ locals }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	if (!locals.user) redirect(303, '/login?next=/brushes/upload');
	const db = getDb();
	const { donate_url } = db
		.prepare('SELECT donate_url FROM users WHERE id = ?')
		.get(locals.user.id) as {
		donate_url: string | null;
	};
	return {
		needs: {
			email: !locals.user.emailVerified,
			twoFactor: !locals.user.twoFactor
		},
		usage: quotaReport(quotaUse(db, locals.user.id), tierOf(db, locals.user.id)),
		donate: donate_url
	};
};
