#!/usr/bin/env node
// Makes the site's community-pack signing key (S21-T12):
//
//   node apps/web/scripts/brush-signing-key.mjs /etc/krayumi/brush-signing-key.pem
//
// Writes the private key (PKCS#8 PEM, readable by its owner only) and prints the public key
// for the app (apps/native/src/community.rs PACK_KEYS). Point the site at it with
// BRUSH_SIGNING_KEY_FILE. Keep the private key off every other machine; if it ever leaks,
// make a new one, put its public key in the app, and sign every pack again.
import { createHash, createPublicKey, generateKeyPairSync } from 'node:crypto';
import { existsSync, writeFileSync } from 'node:fs';

const out = process.argv[2];
if (!out) {
	console.error('Use: brush-signing-key.mjs <where to write the private key>');
	process.exit(2);
}
if (existsSync(out)) {
	console.error(`${out} exists already: not replaced.`);
	process.exit(1);
}
const { privateKey } = generateKeyPairSync('ed25519');
writeFileSync(out, privateKey.export({ format: 'pem', type: 'pkcs8' }), { mode: 0o600 });
const raw = createPublicKey(privateKey).export({ format: 'der', type: 'spki' }).subarray(-32);
const keyId = createHash('sha256').update(raw).digest('hex').slice(0, 16);
console.log(`Private key written to ${out} (only you can read it).`);
console.log(`Public key for the app (PACK_KEYS): ("${keyId}", "${raw.toString('base64')}")`);
