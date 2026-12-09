import { generateKeyPairSync } from 'node:crypto';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { listing, siteSigner, signerFromPem, verifyListing } from './pack-sign';

const pem = () =>
	generateKeyPairSync('ed25519').privateKey.export({ format: 'pem', type: 'pkcs8' }) as string;
const FILES = [
	{ path: 'pack.json', sha256: 'a'.repeat(64), bytes: 10 },
	{ path: 'brush-01.myb', sha256: 'b'.repeat(64), bytes: 20 }
];

describe('pack signatures', () => {
	it('the listing is plain and in path order, whatever order the files come in', () => {
		expect(listing('pk1', FILES)).toBe(
			`krayumi-pack-v1\npk1\nbrush-01.myb ${'b'.repeat(64)} 20\npack.json ${'a'.repeat(64)} 10\n`
		);
		expect(listing('pk1', [...FILES].reverse())).toBe(listing('pk1', FILES));
	});
	it('a signature checks out with the public key; any change to the listing fails it', () => {
		const s = signerFromPem(pem());
		expect(s.keyId).toMatch(/^[0-9a-f]{16}$/);
		expect(Buffer.from(s.publicKey, 'base64')).toHaveLength(32);
		const m = listing('pk1', FILES);
		const sig = s.sign(m);
		expect(verifyListing(m, sig, s.publicKey)).toBe(true);
		const swapped = listing('pk1', [{ ...FILES[0], sha256: 'c'.repeat(64) }, FILES[1]]);
		expect(verifyListing(swapped, sig, s.publicKey)).toBe(false);
		expect(verifyListing(listing('pk2', FILES), sig, s.publicKey)).toBe(false);
		expect(verifyListing(m, sig, signerFromPem(pem()).publicKey)).toBe(false);
	});
	it('no key file, or not an Ed25519 one: no signer (nothing is published)', () => {
		expect(siteSigner(undefined)).toBeNull();
		expect(siteSigner('/nope/key.pem')).toBeNull();
		const dir = mkdtempSync(join(tmpdir(), 'sign-'));
		const rsa = generateKeyPairSync('rsa', { modulusLength: 1024 }).privateKey.export({
			format: 'pem',
			type: 'pkcs8'
		}) as string;
		writeFileSync(join(dir, 'rsa.pem'), rsa);
		expect(siteSigner(join(dir, 'rsa.pem'))).toBeNull();
		writeFileSync(join(dir, 'ok.pem'), pem());
		expect(siteSigner(join(dir, 'ok.pem'))?.keyId).toMatch(/^[0-9a-f]{16}$/);
	});
});
