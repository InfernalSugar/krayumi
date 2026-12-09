import { error, json } from '@sveltejs/kit';
import { getDb } from '#lib/server/db.js';
import { checkCode } from '#lib/server/two-factor.js';
import { tellOwner } from '#lib/server/email-verify.js';
import {
	finishRegistration,
	MAX_PASSKEYS,
	registrationOptions,
	relyingParty
} from '#lib/server/passkeys.js';
import type { RequestHandler } from './$types';

/**
 * Adding a passkey (#766), in two steps from the account page:
 * `{ step: 'options', code }` (a right code from the app) → the browser's instructions;
 * `{ step: 'finish', response, name }` → kept.
 */
export const POST: RequestHandler = async ({ locals, request, url }) => {
	const user = locals.user;
	if (!user) error(401);
	if (!user.twoFactor) return json({ message: 'Turn on two-step sign-in first.' }, { status: 403 });
	const body = (await request.json().catch(() => null)) as Record<string, unknown> | null;
	const db = getDb();
	const rp = relyingParty(url);
	if (body?.step === 'options') {
		if (!checkCode(db, user.id, String(body.code ?? '')))
			return json({ message: 'Enter a code from your authenticator app.' }, { status: 400 });
		const options = await registrationOptions(db, user, rp);
		if (!options)
			return json({ message: `You can have up to ${MAX_PASSKEYS} passkeys.` }, { status: 400 });
		return json({ options });
	}
	if (body?.step === 'finish' && body.response && typeof body.response === 'object') {
		const r = await finishRegistration(
			db,
			user.id,
			body.response as never,
			String(body.name ?? ''),
			rp
		);
		if (!r.ok) return json({ message: r.message }, { status: 400 });
		await tellOwner(
			db,
			user.id,
			'A passkey was added',
			'A passkey was added to your Krayumi account for two-step sign-in.'
		);
		return json({ ok: true });
	}
	error(400);
};
