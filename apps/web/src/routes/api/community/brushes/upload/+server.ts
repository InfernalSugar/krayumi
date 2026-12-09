import { error, json } from '@sveltejs/kit';
import {
	BRUSH_CONVERT_BIN,
	BRUSH_UPLOADS,
	CLAMD_HOST,
	CLAMD_PORT,
	CLAMD_SOCKET
} from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { UploadsPausedError } from '#lib/server/brush-store/store.js';
import { checkIntake } from '#lib/server/brush-intake.js';
import { convertUpload, converterPath } from '#lib/server/brush-convert.js';
import { addStrike, standingOf } from '#lib/server/takedown.js';
import { clamdFrom, health, scan } from '#lib/server/clamav.js';
import { checkPack } from '#lib/server/pack-check.js';
import { readCappedBytes } from '#lib/server/util.js';
import { RateLimiter } from '#lib/server/ratelimit.js';
import { BRUSH_LIMITS, mayUpload } from '#lib/community/brush-rules.js';
import type { RequestHandler } from './$types';

/**
 * A community-brush upload (S21-T03): the file's bytes as the body, its name in `?name=`.
 *
 * Signed in → allowed by their strikes → uploads not paused → the intake gate (S21-T03) →
 * scanned for viruses, failing closed (S21-T05) → converted in the locked-down converter
 * (S21-T04) → its output checked again (S21-T05) → the original kept in the private
 * quarantine. The checks that publish it (S21-T06 onwards) aren't built yet, so this is off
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

	// viruses: fail closed (no scanner, stale signatures or no clear "OK" refuse it)
	const clamd = clamdFrom({ CLAMD_SOCKET, CLAMD_HOST, CLAMD_PORT });
	const scanner = await health(clamd);
	if (!scanner.ok) {
		console.error('brush upload refused: virus scanner not ready:', scanner.reason);
		error(503, 'Uploads can’t be checked for viruses right now. Please try again later.');
	}
	const scanned = await scan(clamd, bytes);
	if (!scanned.ok && scanned.infected) {
		addStrike(getDb(), locals.user.id, 'severe', `upload flagged by ClamAV: ${scanned.signature}`);
		return json(
			{
				ok: false,
				code: 'infected',
				message: `The virus scanner flagged this file (${scanned.signature}), so it was refused. Please scan your computer.`
			},
			{ status: 422 }
		);
	}
	if (!scanned.ok) {
		console.error('brush upload refused: scan failed:', scanned.reason);
		error(503, 'Uploads can’t be checked for viruses right now. Please try again later.');
	}

	// fail closed: no converter, no upload
	const bin = converterPath(BRUSH_CONVERT_BIN);
	if (!bin) error(503, 'Brush files can’t be read right now. Please try again later.');
	const converted = await convertUpload(bin, name, bytes, BRUSH_LIMITS[tier].brushesPerPack);
	if (!converted.ok)
		return json({ ok: false, code: 'unreadable', message: converted.message }, { status: 422 });
	// the converter's output, checked again
	const problem = checkPack(converted.pack.files, BRUSH_LIMITS[tier].brushesPerPack);
	if (problem) {
		console.error('brush upload refused: converted pack failed its check:', problem);
		return json(
			{
				ok: false,
				code: 'unreadable',
				message: 'This file couldn’t be read safely, so it was refused.'
			},
			{ status: 422 }
		);
	}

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
