import { error, json } from '@sveltejs/kit';
import {
	BRUSH_CONVERT_BIN,
	BRUSH_UPLOADS,
	CLAMD_HOST,
	CLAMD_PORT,
	CLAMD_SOCKET,
	CSAM_HASH_LIST,
	BRUSH_ALARM_SITE_PER_HOUR,
	BRUSH_ALARM_ACCOUNT_PER_HOUR
} from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { UploadsPausedError } from '#lib/server/brush-store/store.js';
import { checkIntake } from '#lib/server/brush-intake.js';
import {
	checkPackFits,
	checkRoom,
	quotaReport,
	quotaUse,
	tierOf
} from '#lib/server/brush-quota.js';
import { convertUpload, converterPath, innerHashes } from '#lib/server/brush-convert.js';
import { addStrike, standingOf } from '#lib/server/takedown.js';
import { clamdFrom, health, scan } from '#lib/server/clamav.js';
import { checkPack } from '#lib/server/pack-check.js';
import { hashesOf, holdUpload, knownMatch, loadHashList, openCase } from '#lib/server/csam.js';
import { moderate } from '#lib/server/community.js';
import { readCappedBytes } from '#lib/server/util.js';
import { RateLimiter } from '#lib/server/ratelimit.js';
import { BRUSH_LIMITS, mayUpload } from '#lib/community/brush-rules.js';
import { checkText } from '#lib/community/text-check.js';
import { checkSpikes, logAction, recordAttempt } from '#lib/server/brush-watch.js';
import type { RequestHandler } from './$types';

/**
 * A community-brush upload: the file's bytes as the body, its name in `?name=`.
 *
 * 1. signed in, allowed by their strikes (S21-T01), uploads not paused (S21-T02);
 * 2. the upload's own hashes, and those of every file inside it when it's a zip (hashed in
 *    the locked-down converter), against the known-abuse list (S21-T06): before anything
 *    else, so even an upload the next checks would refuse is matched;
 * 3. room for one more pack: packs, new packs a day, space (S21-T08); the intake gate
 *    (S21-T03); 4. the virus scan (S21-T05);
 * 5. the locked-down converter (S21-T04), which also hands back every picture, decoded;
 * 6. the pack fits: its brushes and size against the limits (S21-T08); the converter's output
 *    checked again (S21-T05), and the brush names in it against the
 *    community text rules: no links, no banned words (S21-T07);
 * 7. every picture, the upload's own and the pack's, through the NSFW guard (S21-T06): a hit
 *    is kept back for a person to review;
 * 8. the original kept in the private quarantine.
 *
 * Every check fails closed. Publishing (S21-T09 on) isn't built yet, so this is off unless
 * BRUSH_UPLOADS=on. (Email verification, S21-T15, comes before it's turned on.)
 */

/** 30 upload tries an hour per account (the packs-a-day limit is S21-T08). */
const triesByUser = new RateLimiter(30, (60 * 60 * 1000) / 30);

const UNCHECKED = 'Uploads can’t be checked right now. Please try again later.';
const refused = (code: string, message: string) =>
	json({ ok: false, code, message }, { status: 422 });

export const POST: RequestHandler = async ({ request, locals, url, getClientAddress }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	if (!locals.user) error(401, 'Sign in to upload brushes.');
	// (S21-T15: a verified email and two-step sign-in to share brushes)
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
	if (!triesByUser.take(locals.user.id)) error(429, 'Too many uploads. Try again in a while.');
	const db = getDb();
	const user = locals.user;
	// every try counted; a spike tells the owner at once (S21-T13)
	recordAttempt(db, user.id);
	await checkSpikes(
		db,
		{
			siteHour: Number(BRUSH_ALARM_SITE_PER_HOUR) || 120,
			accountHour: Number(BRUSH_ALARM_ACCOUNT_PER_HOUR) || 12
		},
		getBrushStore().guard.notify
	);
	const standing = standingOf(db, user.id);
	if (!mayUpload(standing))
		error(
			403,
			standing.state === 'paused'
				? `You can upload again on ${new Date(standing.until).toUTCString().slice(0, 16)}.`
				: 'This account can no longer upload brushes.'
		);
	const store = getBrushStore();
	if (store.pausedReason()) error(503, 'Uploads are paused for now. Please try again later.');

	const tier = tierOf(db, user.id);
	const limits = BRUSH_LIMITS[tier];
	if (Number(request.headers.get('content-length') ?? 0) > limits.uploadBytes)
		error(413, `The most you can upload is ${Math.round(limits.uploadBytes / 1e6)} MB.`);
	const bytes = await readCappedBytes(request, limits.uploadBytes);
	if (!bytes) error(413, `The most you can upload is ${Math.round(limits.uploadBytes / 1e6)} MB.`);
	const name = (url.searchParams.get('name') ?? '').slice(0, 200);

	// known child-abuse material: fail closed without a list; a match closes the account
	const list = loadHashList(CSAM_HASH_LIST);
	if (!list) {
		console.error('brush upload refused: no known-abuse hash list (CSAM_HASH_LIST)');
		error(503, UNCHECKED);
	}
	const caseFor = async (matched: string) => {
		await openCase(
			db,
			store.evidence,
			{
				userId: user.id,
				email: user.email ?? '',
				ip: getClientAddress(),
				filename: name,
				bytes,
				matched
			},
			store.guard.notify
		);
		error(403, 'This account has been closed.');
	};
	// fail closed: no converter, no upload
	const bin = converterPath(BRUSH_CONVERT_BIN);
	if (!bin) error(503, UNCHECKED);
	const own = knownMatch(list, [hashesOf(bytes)]);
	if (own) await caseFor(own);
	// every file inside a zip, whatever the upload says it is and before any check can refuse it
	const inside = await innerHashes(bin, bytes);
	if (!inside) error(503, UNCHECKED);
	const inner = knownMatch(list, inside);
	if (inner) await caseFor(inner);

	// the limits (S21-T08): room for one more pack, after the abuse matching (which runs on
	// every upload, at its limits or not)
	const use = quotaUse(db, user.id);
	const noRoom = checkRoom(use, tier);
	if (noRoom) return refused(noRoom.code, noRoom.message);

	const intake = checkIntake(name, bytes, tier);
	if (!intake.ok) return refused(intake.code, intake.message);

	// viruses: fail closed (no scanner, stale signatures or no clear "OK" refuse it)
	const clamd = clamdFrom({ CLAMD_SOCKET, CLAMD_HOST, CLAMD_PORT });
	const scanner = await health(clamd);
	if (!scanner.ok) {
		console.error('brush upload refused: virus scanner not ready:', scanner.reason);
		error(503, UNCHECKED);
	}
	const scanned = await scan(clamd, bytes);
	if (!scanned.ok && scanned.infected) {
		addStrike(db, user.id, 'severe', `upload flagged by ClamAV: ${scanned.signature}`);
		return refused(
			'infected',
			`The virus scanner flagged this file (${scanned.signature}), so it was refused. Please scan your computer.`
		);
	}
	if (!scanned.ok) {
		console.error('brush upload refused: scan failed:', scanned.reason);
		error(503, UNCHECKED);
	}

	// (one more than a pack may hold: a file with too many is refused, not cut short)
	const converted = await convertUpload(bin, name, bytes, limits.brushesPerPack + 1);
	if (!converted.ok) return refused('unreadable', converted.message);
	const pack = converted.pack;
	const packBytes = pack.files.reduce((n, f) => n + f.bytes.byteLength, 0);
	const tooBig = checkPackFits(use, tier, { brushes: pack.names.length, bytes: packBytes });
	if (tooBig) return refused(tooBig.code, tooBig.message);

	// the names inside the file are shown on the website: the community text rules (S21-T07)
	for (const [i, n] of pack.names.entries()) {
		const problem = checkText(n, 'name', { required: true });
		if (problem)
			return refused(
				'text',
				`Brush ${i + 1} in this file has a name that isn't allowed: ${problem.message}`
			);
	}

	const problem = checkPack(pack.files, limits.brushesPerPack);
	if (problem) {
		console.error('brush upload refused: converted pack failed its check:', problem);
		return refused('unreadable', 'This file couldn’t be read safely, so it was refused.');
	}

	// the NSFW guard on every picture: a hit waits for a person; no answer refuses it
	const pictures = [
		...pack.scan.pictures,
		...pack.files.filter((f) => f.kind === 'png').map((f) => f.bytes)
	];
	let flagged = false;
	for (const p of pictures) {
		const m = await moderate(p);
		if (m.safe) continue;
		if (m.reason !== 'nsfw') {
			console.error('brush upload refused: NSFW guard unavailable:', m.reason);
			error(503, UNCHECKED);
		}
		flagged = true;
		break;
	}

	try {
		const id = await store.quarantineUpload(user.id, name, bytes, Date.now(), packBytes);
		if (flagged) {
			holdUpload(db, id, 'nsfw guard');
			logAction(db, 'system', 'hold', `upload:${id}`, 'a picture the NSFW guard flagged');
		}
		return json(
			{
				ok: true,
				id,
				status: flagged ? 'review' : 'checking',
				...(flagged ? { message: 'A person will look at this pack before it can be shared.' } : {}),
				brushes: pack.names.length,
				names: pack.names,
				usage: quotaReport(quotaUse(db, user.id), tier)
			},
			{ status: 202 }
		);
	} catch (e) {
		if (e instanceof UploadsPausedError)
			error(503, 'Uploads are paused for now. Please try again later.');
		throw e;
	}
};
