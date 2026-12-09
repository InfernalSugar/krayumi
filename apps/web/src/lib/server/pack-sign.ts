/**
 * Signing community packs (S21-T12, ADR-0018). Each published pack is signed with the site's
 * Ed25519 key over a plain listing of its files and their SHA-256s; the app checks that
 * signature with the public key built into it, then each file's SHA-256, before installing.
 * So a file changed anywhere between the site and the app (storage, cache, network) is
 * refused, even by a brush store that was broken into.
 *
 * The private key: a PKCS#8 PEM file at BRUSH_SIGNING_KEY_FILE, readable by the site only
 * (`scripts/brush-signing-key.mjs` makes one and prints the public key for the app). Without
 * it, nothing is published (fail closed).
 */
import {
	createHash,
	createPrivateKey,
	createPublicKey,
	sign,
	verify,
	type KeyObject
} from 'node:crypto';
import { readFileSync } from 'node:fs';

export const LISTING_HEADER = 'krayumi-pack-v1';

export interface ListedFile {
	path: string;
	sha256: string;
	bytes: number;
}

/** What's signed: the header, the pack's id, then each file (by path) with its SHA-256 and size. */
export function listing(packId: string, files: ListedFile[]): string {
	const lines = [...files]
		.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))
		.map((f) => `${f.path} ${f.sha256} ${f.bytes}`);
	return [LISTING_HEADER, packId, ...lines].join('\n') + '\n';
}

export interface Signer {
	/** the first 16 hex of the public key's SHA-256 */
	keyId: string;
	/** the raw 32-byte public key, base64 (built into the app) */
	publicKey: string;
	sign(message: string): string;
}

export function signerFromPem(pem: string): Signer {
	const key: KeyObject = createPrivateKey(pem);
	if (key.asymmetricKeyType !== 'ed25519') throw new Error('the signing key must be Ed25519');
	const raw = createPublicKey(key).export({ format: 'der', type: 'spki' }).subarray(-32);
	return {
		keyId: createHash('sha256').update(raw).digest('hex').slice(0, 16),
		publicKey: raw.toString('base64'),
		sign: (m) => sign(null, Buffer.from(m), key).toString('base64')
	};
}

let cached: { path: string; signer: Signer } | null = null;

/** The site's signer (BRUSH_SIGNING_KEY_FILE), or null when there's none: then nothing is
 * published. */
export function siteSigner(path = process.env.BRUSH_SIGNING_KEY_FILE): Signer | null {
	if (!path) return null;
	if (cached?.path === path) return cached.signer;
	try {
		cached = { path, signer: signerFromPem(readFileSync(path, 'utf8')) };
		return cached.signer;
	} catch (e) {
		console.error('brush signing key unreadable:', (e as Error).message);
		return null;
	}
}

/** Checks a signature with a raw base64 public key (what the app does, in tests). */
export function verifyListing(message: string, signature: string, publicKey: string): boolean {
	const spki = Buffer.concat([
		Buffer.from('302a300506032b6570032100', 'hex'),
		Buffer.from(publicKey, 'base64')
	]);
	const key = createPublicKey({ key: spki, format: 'der', type: 'spki' });
	return verify(null, Buffer.from(message), key, Buffer.from(signature, 'base64'));
}
