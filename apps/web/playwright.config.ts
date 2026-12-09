import { createHash, createPublicKey, generateKeyPairSync } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { defineConfig } from '@playwright/test';

/** Throwaway community-brush storage (folders on disk) for the e2e site. */
// (set once by the runner and inherited by its workers, so every process names the same folder)
process.env.PP_E2E_BRUSH_STORE ??= `${process.env.TMPDIR ?? '/tmp'}/pp-e2e-brushes-${Date.now()}`;
export const E2E_BRUSH_STORE = process.env.PP_E2E_BRUSH_STORE as string;

/** The e2e site's database (some tests set up what only Google sign-in could, e.g. an admin). */
process.env.PP_E2E_DB ??= `${process.env.TMPDIR ?? '/tmp'}/pp-e2e-${Date.now()}.db`;
export const E2E_DB = process.env.PP_E2E_DB as string;
/** The e2e site's pack-signing key (S21-T12), made once per run; its raw public key for the
 * tests that check signatures as the app does. */
const SIGNING_KEY = `${process.env.TMPDIR ?? '/tmp'}/pp-e2e-signing-${process.env.PP_E2E_DB?.split('-').pop()}.pem`;
if (!process.env.PP_E2E_PACK_KEY) {
	const { privateKey } = generateKeyPairSync('ed25519');
	writeFileSync(SIGNING_KEY, privateKey.export({ format: 'pem', type: 'pkcs8' }) as string, {
		mode: 0o600
	});
	process.env.PP_E2E_PACK_KEY = createPublicKey(privateKey)
		.export({ format: 'der', type: 'spki' })
		.subarray(-32)
		.toString('base64');
}
export const E2E_PACK_KEY = process.env.PP_E2E_PACK_KEY as string;
/** Where the e2e site's emails go (S21-T15). */
export const E2E_OUTBOX = `${process.env.PP_E2E_DB}-outbox`;
/** The e2e site's owner (ADMIN_EMAILS). */
export const E2E_ADMIN = 'e2e-owner@example.com';

/** A harmless stand-in for a known-abuse file (S21-T06): tests never use real material. Its
 * SHA-256 is the only entry of the e2e site's hash list. */
export const E2E_MARKER = 'KRAYUMI SAFETY PIPELINE TEST FILE - NOT ABUSE MATERIAL\n';
const HASH_LIST = `${E2E_BRUSH_STORE}-hashes.txt`;
mkdirSync(E2E_BRUSH_STORE, { recursive: true });
writeFileSync(
	HASH_LIST,
	`# e2e only: the test marker\n${createHash('sha256').update(E2E_MARKER).digest('hex')}\n`
);

// On CI (a slower machine): a test that fails tries again (twice) before it counts, as the
// studio's do: a sign-up there has missed its 5 s wait now and then.
export default defineConfig({
	testMatch: '**/*.e2e.{ts,js}',
	retries: process.env.CI ? 2 : 0,
	webServer: [
		{
			command: 'npm run build && npm run preview',
			port: 4173,
			env: {
				// throwaway database for e2e runs
				DATABASE_PATH: E2E_DB,
				// community critique on, with a fake safety check (e2e/fake-ref-service.mjs)
				COMMUNITY: 'on',
				REF_SERVICE_URL: 'http://127.0.0.1:8799',
				BRUSH_STORE_DIR: E2E_BRUSH_STORE,
				BRUSH_UPLOADS: 'on',
				// a stand-in virus scanner (e2e/fake-clamd.mjs)
				CLAMD_HOST: '127.0.0.1',
				CLAMD_PORT: '8798',
				CSAM_HASH_LIST: HASH_LIST,
				ADMIN_EMAILS: E2E_ADMIN,
				BRUSH_SIGNING_KEY_FILE: SIGNING_KEY,
				// (low, so a test's burst raises the alarm: S21-T13)
				BRUSH_ALARM_ACCOUNT_PER_HOUR: '6',
				// emails written to a folder, for the tests to read (S21-T15)
				EMAIL_OUTBOX_DIR: E2E_OUTBOX,
				// (every test signs in from this one address)
				AUTH_IP_LIMIT: '1000'
			}
		},
		{ command: 'node e2e/fake-ref-service.mjs', url: 'http://127.0.0.1:8799/api/health' },
		{ command: 'node e2e/fake-clamd.mjs', port: 8798 },
		// `pnpm dev` serves files differently (e.g. WASM from outside apps/web), so smoke-test it too.
		{
			command: 'npx vite dev --port 5179 --strictPort',
			port: 5179,
			env: {
				DATABASE_PATH: `${process.env.TMPDIR ?? '/tmp'}/pp-e2e-dev-${Date.now()}.db`,
				COMMUNITY: 'off'
			}
		}
	],
	projects: [
		{ name: 'build', use: { baseURL: 'http://localhost:4173' } },
		{
			name: 'dev',
			use: { baseURL: 'http://localhost:5179' },
			testMatch: ['**/smoke.e2e.ts', '**/dev-pictures.e2e.ts', '**/keypoints.e2e.ts']
		}
	]
});
