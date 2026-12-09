/**
 * Passkeys (#766): a second way to do the second step of signing in, beside the authenticator
 * app (two-factor.ts). A passkey is kept by the phone, computer or security key and unlocked
 * with its fingerprint, face or PIN; Krayumi keeps only its public key.
 *
 * - Only with two-step sign-in on: the app's codes and the recovery codes stay the way back in
 *   when a device is lost. Turning two-step sign-in off removes the passkeys too.
 * - Adding one asks for a code from the app first (a stolen session can't add its own).
 * - At sign-in, the /login/two-factor page offers "Use a passkey" when the account has one.
 *   Changing the Donate link, password or email still asks for a code from the app.
 */
import {
	generateAuthenticationOptions,
	generateRegistrationOptions,
	verifyAuthenticationResponse,
	verifyRegistrationResponse,
	type AuthenticationResponseJSON,
	type RegistrationResponseJSON
} from '@simplewebauthn/server';
import type { DB } from './db';
import { challengeId, CHALLENGE_TRIES } from './two-factor';

export const MAX_PASSKEYS = 10;
const SETUP_MINUTES = 5;

/** Where the site is: the passkey belongs to this host and only works there. */
export interface RelyingParty {
	id: string;
	origin: string;
}
export const relyingParty = (url: URL): RelyingParty => ({ id: url.hostname, origin: url.origin });

interface Row {
	id: string;
	public_key: Buffer;
	counter: number;
	transports: string;
}

export function listPasskeys(db: DB, userId: string) {
	return db
		.prepare(
			'SELECT id, name, created_at AS created, last_used_at AS lastUsed FROM passkeys WHERE user_id = ? ORDER BY created_at'
		)
		.all(userId) as { id: string; name: string; created: number; lastUsed: number | null }[];
}

export const hasPasskeys = (db: DB, userId: string) =>
	!!db.prepare('SELECT 1 FROM passkeys WHERE user_id = ?').get(userId);

const rows = (db: DB, userId: string) =>
	db
		.prepare('SELECT id, public_key, counter, transports FROM passkeys WHERE user_id = ?')
		.all(userId) as Row[];

const transportsOf = (r: Row) => JSON.parse(r.transports) as never[];

/** The browser's instructions for making a passkey (after a right code from the app). */
export async function registrationOptions(
	db: DB,
	user: { id: string; email: string | null; name: string },
	rp: RelyingParty,
	now = Date.now()
) {
	const mine = rows(db, user.id);
	if (mine.length >= MAX_PASSKEYS) return null;
	const options = await generateRegistrationOptions({
		rpName: 'Krayumi',
		rpID: rp.id,
		userName: user.email ?? user.id,
		userDisplayName: user.name || user.email || 'Krayumi',
		userID: new TextEncoder().encode(user.id),
		attestationType: 'none',
		excludeCredentials: mine.map((r) => ({ id: r.id, transports: transportsOf(r) })),
		authenticatorSelection: { residentKey: 'preferred', userVerification: 'preferred' }
	});
	db.prepare(
		'INSERT OR REPLACE INTO passkey_setups (user_id, challenge, expires_at) VALUES (?, ?, ?)'
	).run(user.id, options.challenge, now + SETUP_MINUTES * 60_000);
	return options;
}

/** Keeps the passkey the browser made; a message when it can't. */
export async function finishRegistration(
	db: DB,
	userId: string,
	response: RegistrationResponseJSON,
	name: string,
	rp: RelyingParty,
	now = Date.now()
): Promise<{ ok: true } | { ok: false; message: string }> {
	const setup = db
		.prepare('SELECT challenge, expires_at FROM passkey_setups WHERE user_id = ?')
		.get(userId) as { challenge: string; expires_at: number } | undefined;
	db.prepare('DELETE FROM passkey_setups WHERE user_id = ?').run(userId);
	if (!setup || setup.expires_at < now)
		return { ok: false, message: 'That took too long: start again.' };
	if (rows(db, userId).length >= MAX_PASSKEYS)
		return { ok: false, message: `You can have up to ${MAX_PASSKEYS} passkeys.` };
	let info;
	try {
		const r = await verifyRegistrationResponse({
			response,
			expectedChallenge: setup.challenge,
			expectedOrigin: rp.origin,
			expectedRPID: rp.id,
			requireUserVerification: false
		});
		if (!r.verified) throw new Error('not verified');
		info = r.registrationInfo;
	} catch {
		return { ok: false, message: 'The passkey couldn’t be checked. Try again.' };
	}
	const c = info.credential;
	const taken = db.prepare('SELECT 1 FROM passkeys WHERE id = ?').get(c.id);
	if (taken) return { ok: false, message: 'That passkey is added already.' };
	db.prepare(
		'INSERT INTO passkeys (id, user_id, public_key, counter, transports, name, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)'
	).run(
		c.id,
		userId,
		Buffer.from(c.publicKey),
		c.counter,
		JSON.stringify(c.transports ?? []),
		name.trim().slice(0, 40) || 'Passkey',
		now
	);
	return { ok: true };
}

export function removePasskey(db: DB, userId: string, id: string): boolean {
	return (
		db.prepare('DELETE FROM passkeys WHERE id = ? AND user_id = ?').run(id, userId).changes > 0
	);
}

/** The challenge's account, while it's still good. */
function liveChallenge(db: DB, token: string) {
	return db
		.prepare(
			'SELECT user_id, next, tries, expires_at, passkey_challenge FROM login_challenges WHERE id = ?'
		)
		.get(challengeId(token)) as
		| {
				user_id: string;
				next: string;
				tries: number;
				expires_at: number;
				passkey_challenge: string | null;
		  }
		| undefined;
}

/** Whether the sign-in waiting for its second step can use a passkey. */
export function challengeHasPasskeys(db: DB, token: string, now = Date.now()): boolean {
	const row = liveChallenge(db, token);
	return !!row && row.expires_at >= now && hasPasskeys(db, row.user_id);
}

/** The browser's instructions for signing in with one of the account's passkeys. */
export async function loginOptions(db: DB, token: string, rp: RelyingParty, now = Date.now()) {
	const row = liveChallenge(db, token);
	if (!row || row.expires_at < now || row.tries >= CHALLENGE_TRIES) return null;
	const mine = rows(db, row.user_id);
	if (!mine.length) return null;
	const options = await generateAuthenticationOptions({
		rpID: rp.id,
		allowCredentials: mine.map((r) => ({ id: r.id, transports: transportsOf(r) })),
		userVerification: 'preferred'
	});
	db.prepare('UPDATE login_challenges SET passkey_challenge = ? WHERE id = ?').run(
		options.challenge,
		challengeId(token)
	);
	return options;
}

/** The passkey's answer to a sign-in's challenge: like answerChallenge for a code. */
export async function answerWithPasskey(
	db: DB,
	token: string,
	response: AuthenticationResponseJSON,
	rp: RelyingParty,
	now = Date.now()
): Promise<{ ok: true; userId: string; next: string } | { ok: false; gone: boolean }> {
	const id = challengeId(token);
	const row = liveChallenge(db, token);
	if (!row || row.expires_at < now || row.tries >= CHALLENGE_TRIES) {
		db.prepare('DELETE FROM login_challenges WHERE id = ?').run(id);
		return { ok: false, gone: true };
	}
	const wrong = () => {
		db.prepare(
			'UPDATE login_challenges SET tries = tries + 1, passkey_challenge = NULL WHERE id = ?'
		).run(id);
		return { ok: false as const, gone: row.tries + 1 >= CHALLENGE_TRIES };
	};
	const key = db
		.prepare(
			'SELECT id, public_key, counter, transports FROM passkeys WHERE id = ? AND user_id = ?'
		)
		.get(String(response?.id ?? ''), row.user_id) as Row | undefined;
	if (!key || !row.passkey_challenge) return wrong();
	let newCounter: number;
	try {
		const r = await verifyAuthenticationResponse({
			response,
			expectedChallenge: row.passkey_challenge,
			expectedOrigin: rp.origin,
			expectedRPID: rp.id,
			credential: {
				id: key.id,
				publicKey: new Uint8Array(key.public_key),
				counter: key.counter,
				transports: transportsOf(key)
			},
			requireUserVerification: false
		});
		if (!r.verified) return wrong();
		newCounter = r.authenticationInfo.newCounter;
	} catch {
		return wrong();
	}
	db.transaction(() => {
		db.prepare('UPDATE passkeys SET counter = ?, last_used_at = ? WHERE id = ?').run(
			newCounter,
			now,
			key.id
		);
		db.prepare('DELETE FROM login_challenges WHERE id = ?').run(id);
	})();
	return { ok: true, userId: row.user_id, next: row.next };
}
