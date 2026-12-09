import { error, json } from '@sveltejs/kit';
import { getDb } from '#lib/server/db.js';
import { signIn } from '#lib/server/auth.js';
import { authByIp } from '#lib/server/ratelimit.js';
import { CHALLENGE_COOKIE } from '#lib/server/login-challenge.js';
import { answerWithPasskey, loginOptions, relyingParty } from '#lib/server/passkeys.js';
import type { RequestHandler } from './$types';

/**
 * The second step of signing in with a passkey (#766): `{ step: 'options' }` → the browser's
 * instructions; `{ step: 'finish', response }` → signed in, and where to go next.
 */
export const POST: RequestHandler = async ({ request, cookies, url, getClientAddress }) => {
	const token = cookies.get(CHALLENGE_COOKIE);
	const gone = { message: 'It took too long, or too many tries. Sign in again.', gone: true };
	if (!token) return json(gone, { status: 400 });
	if (!authByIp.take(getClientAddress()))
		return json({ message: 'Too many tries. Please wait a few minutes.' }, { status: 429 });
	const body = (await request.json().catch(() => null)) as Record<string, unknown> | null;
	const db = getDb();
	const rp = relyingParty(url);
	if (body?.step === 'options') {
		const options = await loginOptions(db, token, rp);
		return options ? json({ options }) : json(gone, { status: 400 });
	}
	if (body?.step === 'finish' && body.response && typeof body.response === 'object') {
		const r = await answerWithPasskey(db, token, body.response as never, rp);
		if (!r.ok) {
			if (r.gone) {
				cookies.delete(CHALLENGE_COOKIE, { path: '/login' });
				return json(gone, { status: 400 });
			}
			return json(
				{ message: 'That passkey didn’t work. Try again, or type a code.' },
				{ status: 400 }
			);
		}
		cookies.delete(CHALLENGE_COOKIE, { path: '/login' });
		signIn(db, cookies, r.userId);
		return json({ next: r.next });
	}
	error(400);
};
