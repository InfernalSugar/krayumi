#!/usr/bin/env node
// Cases of known child-abuse material caught in brush uploads (S21-T06), for the owner:
//
//   node apps/web/scripts/csam-cases.mjs list              every case, open ones first
//   node apps/web/scripts/csam-cases.mjs show <id>         what a report needs
//   node apps/web/scripts/csam-cases.mjs reported <id> <report reference>
//
// It never opens, shows or copies the material itself: the evidence stays in the locked
// store (evidence_key) for the authorities. How to report: deploy/csam/README.md.
// Uses the site's database (DATABASE_PATH, default <repo>/data/krayumi.db).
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
if (!db.prepare("SELECT 1 FROM sqlite_master WHERE name = 'csam_cases'").get()) {
	console.error('This database has no case table yet: start the site once to update it.');
	process.exit(1);
}

const when = (ms) => (ms ? new Date(ms).toISOString() : '-');
const [cmd = 'list', id, ...rest] = process.argv.slice(2);

if (cmd === 'list') {
	const rows = db
		.prepare('SELECT * FROM csam_cases ORDER BY reported_at IS NOT NULL, created_at DESC')
		.all();
	if (rows.length === 0) console.log('No cases.');
	for (const r of rows)
		console.log(
			`${r.id}  ${when(r.created_at)}  ${r.reported_at ? `reported ${when(r.reported_at)} (${r.report_ref})` : 'NOT REPORTED'}`
		);
} else if (cmd === 'show' && id) {
	const r = db.prepare('SELECT * FROM csam_cases WHERE id = ?').get(id);
	if (!r) {
		console.error('No such case.');
		process.exit(1);
	}
	console.log(
		[
			`Case:            ${r.id}`,
			`Found:           ${when(r.created_at)} (UTC)`,
			`Account id:      ${r.user_id ?? '(account deleted)'}`,
			`Account email:   ${r.user_email || '-'}`,
			`Uploaded from:   ${r.ip}`,
			`File name:       ${r.filename}`,
			`File size:       ${r.bytes} bytes`,
			`Matching hash:   ${r.matched}`,
			`Evidence:        ${r.evidence_key || 'NOT STORED: see the site log'} (locked store; never open it)`,
			`Reported:        ${r.reported_at ? `${when(r.reported_at)}, reference ${r.report_ref}` : 'not yet'}`
		].join('\n')
	);
} else if (cmd === 'reported' && id && rest.length) {
	const n = db
		.prepare('UPDATE csam_cases SET reported_at = ?, report_ref = ? WHERE id = ?')
		.run(Date.now(), rest.join(' ').slice(0, 200), id).changes;
	console.log(n ? 'Marked as reported.' : 'No such case.');
} else {
	console.error('Use: list | show <id> | reported <id> <report reference>');
	process.exit(2);
}
