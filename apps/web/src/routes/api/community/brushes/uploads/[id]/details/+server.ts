import { error, json } from '@sveltejs/kit';
import { BRUSH_CONVERT_BIN, BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { converterPath } from '#lib/server/brush-convert.js';
import { cleanDetails, submitDetails } from '#lib/server/brush-publish.js';
import { tierOf } from '#lib/server/brush-quota.js';
import { readCappedBytes } from '#lib/server/util.js';
import type { RequestHandler } from './$types';

/**
 * A checked upload's details (S21-T09): JSON `{ name, description, tags, licence }`. The pack
 * is published at once, or held for the owner's review (a new account's first packs, or a
 * picture the NSFW guard flagged).
 */
export const POST: RequestHandler = async ({ request, locals, params }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	if (!locals.user) error(401, 'Sign in to upload brushes.');
	if (!locals.user.emailVerified)
		error(
			403,
			'Confirm your email first: the link is in your inbox (your account page sends it again).'
		);
	if (!locals.user.twoFactor)
		error(
			403,
			'Turn on two-step sign-in on your account page first: it keeps your packs and Donate link safe.'
		);
	const text = await readCappedBytes(request, 8_000);
	if (!text) error(413, 'Too long.');
	let body: unknown;
	try {
		body = JSON.parse(new TextDecoder().decode(text));
	} catch {
		error(400, 'Bad JSON');
	}
	const clean = cleanDetails(body);
	if (!clean.ok)
		return json({ ok: false, code: 'details', message: clean.message }, { status: 422 });
	const bin = converterPath(BRUSH_CONVERT_BIN);
	if (!bin) error(503, 'Uploads can’t be checked right now. Please try again later.');
	const db = getDb();
	const r = await submitDetails(
		db,
		getBrushStore(),
		bin,
		locals.user.id,
		params.id,
		clean.details,
		tierOf(db, locals.user.id)
	);
	if (r.status === 'refused')
		return json({ ok: false, code: 'refused', message: r.message }, { status: 422 });
	return json({ ok: true, ...r });
};
