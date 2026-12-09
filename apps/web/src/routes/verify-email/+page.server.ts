import { getDb } from '#lib/server/db.js';
import { followEmailLink, tellOldAddress } from '#lib/server/email-verify.js';
import { logAction } from '#lib/server/brush-watch.js';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = async ({ url }) => {
	const db = getDb();
	const r = followEmailLink(db, url.searchParams.get('token') ?? '');
	if (r?.kind === 'verify') logAction(db, 'system', 'email-verified', `user:${r.userId}`);
	if (r?.kind === 'change') {
		logAction(db, 'system', 'email-changed', `user:${r.userId}`);
		await tellOldAddress(r.from, r.to);
	}
	return { verified: !!r, changedTo: r?.kind === 'change' ? r.to : null };
};
