#!/usr/bin/env node
// The community-brush upload switch and storage totals (S21-T02), run on the server:
//
//   node apps/web/scripts/brush-uploads.mjs status
//   node apps/web/scripts/brush-uploads.mjs pause "too many uploads, checking"
//   node apps/web/scripts/brush-uploads.mjs resume
//
// Uses the site's database (DATABASE_PATH, default <repo>/data/krayumi.db). The switch takes
// effect on the next upload; no restart needed. BRUSH_UPLOADS_PAUSED=1 in the site's
// environment pauses uploads whatever this says.
import Database from 'better-sqlite3';
import { existsSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const path = process.env.DATABASE_PATH || resolve(here, '../../../data/krayumi.db');
if (!existsSync(path)) {
	console.error(`No database at ${path} (set DATABASE_PATH).`);
	process.exit(1);
}
const db = new Database(path);
const hasTables = db
	.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'site_flags'")
	.get();
if (!hasTables) {
	console.error('This database has no brush storage yet: start the site once to update it.');
	process.exit(1);
}

const [cmd = 'status', ...rest] = process.argv.slice(2);
const mb = (n) => `${(n / 1e6).toFixed(1)} MB`;

if (cmd === 'pause') {
	const reason = rest.join(' ').trim() || 'paused by the owner';
	db.prepare(
		"INSERT INTO site_flags (key, value, updated_at) VALUES ('uploads_paused', ?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
	).run(reason, Date.now());
	db.prepare(
		"INSERT INTO moderation_log (at, actor, action, target, reason) VALUES (?, 'owner:cli', 'pause', 'site', ?)"
	).run(Date.now(), reason);
	console.log(`Uploads paused: ${reason}`);
} else if (cmd === 'resume') {
	db.prepare("DELETE FROM site_flags WHERE key = 'uploads_paused'").run();
	db.prepare(
		"INSERT INTO moderation_log (at, actor, action, target, reason) VALUES (?, 'owner:cli', 'resume', 'site', '')"
	).run(Date.now());
	console.log('Uploads open.');
} else if (cmd === 'status') {
	const paused = db.prepare("SELECT value FROM site_flags WHERE key = 'uploads_paused'").get();
	const one = (sql) => Object.values(db.prepare(sql).get())[0] ?? 0;
	console.log(`Uploads: ${paused ? `PAUSED (${paused.value})` : 'open'}`);
	console.log(`Published packs: ${one('SELECT COUNT(*) FROM brush_packs')}`);
	console.log(`Stored files: ${mb(one('SELECT COALESCE(SUM(bytes), 0) FROM brush_blobs'))}`);
	console.log(
		`In quarantine: ${mb(one("SELECT COALESCE(SUM(bytes), 0) FROM brush_uploads WHERE status = 'quarantined'"))}`
	);
} else {
	console.error('Use: status | pause [reason] | resume');
	process.exit(2);
}
