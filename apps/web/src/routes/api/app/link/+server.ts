import { error, json } from '@sveltejs/kit';
import { BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { startLink } from '#lib/server/brush-library.js';
import { RateLimiter } from '#lib/server/ratelimit.js';
import { readCappedBytes } from '#lib/server/util.js';
import type { RequestHandler } from './$types';

/** 10 links an hour per address. */
const linksByIp = new RateLimiter(10, 3600_000 / 10);

/** The desktop app starts linking to an account (S21-T10): `{ name }` → its code, secret and
 * the page to open. */
export const POST: RequestHandler = async ({ request, getClientAddress, url }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	if (!linksByIp.take(getClientAddress())) error(429, 'Too many links. Try again later.');
	const body = await readCappedBytes(request, 2_000);
	let name = '';
	try {
		name = String(
			(JSON.parse(new TextDecoder().decode(body ?? new Uint8Array())) as { name?: unknown }).name ??
				''
		);
	} catch {
		error(400, 'Bad JSON');
	}
	const l = startLink(getDb(), name);
	return json({ ...l, url: `${url.origin}/app/link?code=${encodeURIComponent(l.code)}` });
};
