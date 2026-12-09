import { error, json } from '@sveltejs/kit';
import { BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { pollLink } from '#lib/server/brush-library.js';
import { RateLimiter } from '#lib/server/ratelimit.js';
import { readCappedBytes } from '#lib/server/util.js';
import type { RequestHandler } from './$types';

/** About one ask every 3 s for a link's 10 minutes, a few links at once. */
const pollsByIp = new RateLimiter(600, 3600_000 / 600);

/** The app asks whether its link was approved: `{ poll }` → pending, expired, or its token. */
export const POST: RequestHandler = async ({ request, getClientAddress }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	if (!pollsByIp.take(getClientAddress())) error(429, 'Too many requests.');
	const body = await readCappedBytes(request, 1_000);
	let poll = '';
	try {
		poll = String(
			(JSON.parse(new TextDecoder().decode(body ?? new Uint8Array())) as { poll?: unknown }).poll ??
				''
		);
	} catch {
		error(400, 'Bad JSON');
	}
	if (!/^[A-Za-z0-9_-]{20,100}$/.test(poll)) error(400, 'Bad request');
	return json(pollLink(getDb(), poll));
};
