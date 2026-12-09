import { error, json } from '@sveltejs/kit';
import { BRUSH_CONVERT_BIN, BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { UploadsPausedError } from '#lib/server/brush-store/store.js';
import { checkIntake } from '#lib/server/brush-intake.js';
import { convertUpload, converterPath } from '#lib/server/brush-convert.js';
import { standingOf } from '#lib/server/takedown.js';
import { readCappedBytes } from '#lib/server/util.js';
import { RateLimiter } from '#lib/server/ratelimit.js';
import { BRUSH_LIMITS, mayUpload } from '#lib/community/brush-rules.js';
import type { RequestHandler } from './$types';

/**
 * A community-brush upload (S21-T03): the file's bytes as the body, its name in `?name=`.
 *
 * Signed in → allowed by their strikes → uploads not paused → the intake gate (S21-T03) →
 * converted in the locked-down converter (S21-T04) → the original kept in the private
 * quarantine. The checks that publish it (S21-T05 onwards) aren't built yet, so this is off
 * unless BRUSH_UPLOADS=on. (Email verification, S21-T15, comes before it's turned on.)
 */
/** 30 upload tries an hour per account (the packs-a-day limit is S21-T08). */
const triesByUser = new RateLimiter(30, (60 * 60 * 1000) / 30);

export const POST: RequestHandler = async ({ request, locals, url }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	if (!locals.user) error(401, 'Sign in to upload brushes.');
	if (!triesByUser.take(locals.user.id)) error(429, 'Too many uploads. Try again in a while.');
	const standing = standingOf(getDb(), locals.user.id);
	if (!mayUpload(standing))
		error(
			403,
			standing.state === 'paused'
				? `You can upload again on ${new Date(standing.until).toUTCString().slice(0, 16)}.`
				: 'This account can no longer upload brushes.'
		);
	const store = getBrushStore();
	const paused = store.pausedReason();
	if (paused) error(503, 'Uploads are paused for now. Please try again later.');

	const tier = 'free' as const; // until subscriptions exist (S17-T01)
	const max = BRUSH_LIMITS[tier].uploadBytes;
	if (Number(request.headers.get('content-length') ?? 0) > max)
		error(413, `The most you can upload is ${Math.round(max / 1e6)} MB.`);
	const bytes = await readCappedBytes(request, max);
	if (!bytes) error(413, `The most you can upload is ${Math.round(max / 1e6)} MB.`);
	const name = (url.searchParams.get('name') ?? '').slice(0, 200);
	const intake = checkIntake(name, bytes, tier);
	if (!intake.ok)
		return json({ ok: false, code: intake.code, message: intake.message }, { status: 422 });

	// fail closed: no converter, no upload
	const bin = converterPath(BRUSH_CONVERT_BIN);
	if (!bin) error(503, 'Brush files can’t be read right now. Please try again later.');
	const converted = await convertUpload(bin, name, bytes, BRUSH_LIMITS[tier].brushesPerPack);
	if (!converted.ok)
		return json({ ok: false, code: 'unreadable', message: converted.message }, { status: 422 });

	try {
		const id = await store.quarantineUpload(locals.user.id, name, bytes);
		const names = converted.pack.names;
		return json(
			{ ok: true, id, status: 'checking', brushes: names.length, names },
			{ status: 202 }
		);
	} catch (e) {
		if (e instanceof UploadsPausedError)
			error(503, 'Uploads are paused for now. Please try again later.');
		throw e;
	}
};
