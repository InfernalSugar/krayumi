import { error, json } from '@sveltejs/kit';
import { getDb } from '#lib/server/db.js';
import { createHash } from 'node:crypto';
import type { RequestHandler } from './$types';

/** The app unlinks itself (S21-T10/T12): its own token, sent as `Authorization: Bearer`,
 * stops working at once. */
export const POST: RequestHandler = ({ request }) => {
	const m = /^Bearer ([A-Za-z0-9_-]{20,100})$/.exec(request.headers.get('authorization') ?? '');
	if (!m) error(401, 'No token.');
	const id = createHash('sha256').update(m[1]).digest('hex');
	const gone = getDb().prepare('DELETE FROM app_tokens WHERE id = ?').run(id).changes > 0;
	return json({ ok: gone });
};
