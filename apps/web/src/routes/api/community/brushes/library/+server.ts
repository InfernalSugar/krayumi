import { error, json } from '@sveltejs/kit';
import { BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { appTokenUser, library } from '#lib/server/brush-library.js';
import type { RequestHandler } from './$types';

/** The account's library (S21-T10): published and favourited packs with their files. For the
 * app (its linked token) or the website (a session). */
export const GET: RequestHandler = ({ request, locals }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	const db = getDb();
	const userId = appTokenUser(db, request.headers.get('authorization')) ?? locals.user?.id;
	if (!userId) error(401, 'Link your account first.');
	return json(library(db, getBrushStore(), userId), {
		headers: { 'cache-control': 'private, no-store' }
	});
};
