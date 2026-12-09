/**
 * The site's one BrushStore, configured from the environment (see objects.ts, store.ts).
 */
import {
	BRUSH_CDN_URL,
	BRUSH_NOTIFY_URL,
	BRUSH_STORE_ALERT_MB,
	BRUSH_STORE_DIR,
	BRUSH_STORE_MAX_MB,
	BRUSH_UPLOADS,
	BRUSH_UPLOADS_PAUSED,
	CLAMD_HOST,
	CLAMD_PORT,
	CLAMD_SOCKET,
	R2_ACCESS_KEY_ID,
	R2_ACCOUNT_ID,
	R2_PUBLIC_BUCKET,
	R2_QUARANTINE_BUCKET,
	R2_EVIDENCE_BUCKET,
	R2_SECRET_ACCESS_KEY
} from '$app/env/private';
import { getDb } from '../db';
import { clamdFrom, health } from '../clamav';
import { FsObjectStore, storesFromEnv } from './objects';
import { BrushStore } from './store';

/** Default alarm at 8 GB (R2's free tier is 10 GB); default hard stop at 50 GB (~$0.60/month). */
const mb = (v: string | undefined, dflt: number) => (Number(v) > 0 ? Number(v) : dflt) * 1e6;

let store: BrushStore | undefined;

async function postAlarm(url: string, text: string): Promise<void> {
	await fetch(url, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({ kind: 'brush-storage', text, content: text }),
		signal: AbortSignal.timeout(5000)
	});
}

export function getBrushStore(): BrushStore {
	store ??= (() => {
		const notifyUrl = BRUSH_NOTIFY_URL;
		const { quarantine, published, evidence } = storesFromEnv({
			R2_ACCOUNT_ID,
			R2_ACCESS_KEY_ID,
			R2_SECRET_ACCESS_KEY,
			R2_PUBLIC_BUCKET,
			R2_QUARANTINE_BUCKET,
			R2_EVIDENCE_BUCKET,
			BRUSH_STORE_DIR
		});
		const cdn = BRUSH_CDN_URL || (published instanceof FsObjectStore ? '/brush-files' : '');
		if (!cdn) throw new Error('BRUSH_CDN_URL must be set when brushes are stored on R2');
		return new BrushStore(getDb(), quarantine, published, cdn, evidence, {
			alertBytes: mb(BRUSH_STORE_ALERT_MB, 8000),
			maxBytes: mb(BRUSH_STORE_MAX_MB, 50_000),
			forcePaused: BRUSH_UPLOADS_PAUSED === '1',
			notify: notifyUrl ? (text) => postAlarm(notifyUrl, text) : undefined
		});
	})();
	return store;
}

/** Runs the store's sweep every hour (started once by hooks.server.ts), and, while uploads
 * are on, checks the virus scanner: the owner hears once a day while it's down or stale. */
export function startBrushSweeps(): void {
	let toldAt = 0;
	const run = async () => {
		const store = getBrushStore();
		await store.sweep().catch((e) => console.error('brush-store sweep failed:', e));
		if (BRUSH_UPLOADS !== 'on') return;
		const h = await health(clamdFrom({ CLAMD_SOCKET, CLAMD_HOST, CLAMD_PORT }));
		if (h.ok) {
			toldAt = 0;
			return;
		}
		console.error('virus scanner not ready:', h.reason);
		if (Date.now() - toldAt > 24 * 3600_000) {
			toldAt = Date.now();
			await store.guard.notify?.(`Brush uploads are refused: ${h.reason}.`).catch(() => undefined);
		}
	};
	setTimeout(run, 60_000).unref();
	setInterval(run, 3600_000).unref();
}
