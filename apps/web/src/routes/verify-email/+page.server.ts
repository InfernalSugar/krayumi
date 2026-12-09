import { getDb } from '#lib/server/db.js';
import { verifyEmail } from '#lib/server/email-verify.js';
import { logAction } from '#lib/server/brush-watch.js';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = ({ url }) => {
	const db = getDb();
	const userId = verifyEmail(db, url.searchParams.get('token') ?? '');
	if (userId) logAction(db, 'system', 'email-verified', `user:${userId}`);
	return { verified: !!userId };
};
