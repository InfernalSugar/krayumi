import Database from 'better-sqlite3';
import { existsSync, mkdirSync, renameSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { DATABASE_PATH } from '$app/env/private';

/**
 * SQLite database (one file). Schema is applied idempotently on open; bump
 * SCHEMA_VERSION and add a step to MIGRATIONS for changes.
 */
export type DB = Database.Database;

const MIGRATIONS: string[] = [
	`CREATE TABLE users (
		id TEXT PRIMARY KEY,
		email TEXT UNIQUE,
		name TEXT NOT NULL DEFAULT '',
		password_hash TEXT,
		google_id TEXT UNIQUE,
		created_at INTEGER NOT NULL
	);
	CREATE TABLE sessions (
		id TEXT PRIMARY KEY,
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		expires_at INTEGER NOT NULL
	);
	CREATE INDEX sessions_user ON sessions(user_id);
	CREATE TABLE attempts (
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		at INTEGER NOT NULL,
		data TEXT NOT NULL,
		PRIMARY KEY (user_id, at)
	);
	CREATE TABLE drill_results (
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		at INTEGER NOT NULL,
		data TEXT NOT NULL,
		PRIMARY KEY (user_id, at)
	);
	CREATE TABLE thumbs (
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		at INTEGER NOT NULL,
		data_url TEXT NOT NULL,
		PRIMARY KEY (user_id, at)
	);`,
	`CREATE TABLE tip_votes (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		rule_id TEXT NOT NULL,
		vote INTEGER NOT NULL CHECK (vote IN (-1, 1)),
		category TEXT NOT NULL DEFAULT '',
		score REAL,
		attempt_at INTEGER,
		user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
		created_at INTEGER NOT NULL
	);
	CREATE INDEX tip_votes_rule ON tip_votes(rule_id);
	CREATE UNIQUE INDEX tip_votes_once ON tip_votes(user_id, attempt_at, rule_id) WHERE user_id IS NOT NULL;`,
	// community critique (lib/server/community.ts)
	`CREATE TABLE shared_drawings (
		id TEXT PRIMARY KEY,
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		attempt_at INTEGER,
		reference_id TEXT NOT NULL,
		reference_json TEXT NOT NULL,
		category TEXT NOT NULL,
		png BLOB NOT NULL,
		score REAL,
		rating REAL NOT NULL DEFAULT 1000,
		comparisons INTEGER NOT NULL DEFAULT 0,
		wins INTEGER NOT NULL DEFAULT 0,
		hidden INTEGER NOT NULL DEFAULT 0,
		created_at INTEGER NOT NULL
	);
	CREATE INDEX shared_ref ON shared_drawings(reference_id, hidden);
	CREATE INDEX shared_user ON shared_drawings(user_id, created_at);
	CREATE UNIQUE INDEX shared_attempt ON shared_drawings(user_id, attempt_at) WHERE attempt_at IS NOT NULL;
	CREATE TABLE closer_votes (
		voter_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		a_id TEXT NOT NULL REFERENCES shared_drawings(id) ON DELETE CASCADE,
		b_id TEXT NOT NULL REFERENCES shared_drawings(id) ON DELETE CASCADE,
		winner_id TEXT NOT NULL,
		created_at INTEGER NOT NULL,
		PRIMARY KEY (voter_id, a_id, b_id)
	);
	CREATE TABLE rubric_ratings (
		rater_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		drawing_id TEXT NOT NULL REFERENCES shared_drawings(id) ON DELETE CASCADE,
		proportions INTEGER NOT NULL CHECK (proportions BETWEEN 1 AND 5),
		lines INTEGER NOT NULL CHECK (lines BETWEEN 1 AND 5),
		shading INTEGER NOT NULL CHECK (shading BETWEEN 1 AND 5),
		overall INTEGER NOT NULL CHECK (overall BETWEEN 1 AND 5),
		created_at INTEGER NOT NULL,
		PRIMARY KEY (rater_id, drawing_id)
	);
	CREATE INDEX rubric_drawing ON rubric_ratings(drawing_id);
	CREATE TABLE drawing_reports (
		reporter_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		drawing_id TEXT NOT NULL REFERENCES shared_drawings(id) ON DELETE CASCADE,
		reason TEXT NOT NULL,
		created_at INTEGER NOT NULL,
		PRIMARY KEY (reporter_id, drawing_id)
	);`,
	// daily challenge (lib/server/daily.ts): first scored try per person per day
	`CREATE TABLE daily_scores (
		day TEXT NOT NULL,
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		ref_id TEXT NOT NULL,
		score REAL NOT NULL CHECK (score BETWEEN 1 AND 10),
		attempt_at INTEGER,
		created_at INTEGER NOT NULL,
		PRIMARY KEY (day, user_id)
	);
	CREATE INDEX daily_user ON daily_scores(user_id, day);`,
	// community brushes (S21-T01, lib/server/takedown.ts): copyright takedown requests
	// (private: the sender's name and email) and strikes against accounts
	`CREATE TABLE takedown_requests (
		id TEXT PRIMARY KEY,
		name TEXT NOT NULL,
		email TEXT NOT NULL,
		role TEXT NOT NULL CHECK (role IN ('owner', 'agent')),
		brush TEXT NOT NULL,
		original TEXT NOT NULL,
		details TEXT NOT NULL DEFAULT '',
		signature TEXT NOT NULL,
		status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'removed', 'rejected')),
		created_at INTEGER NOT NULL
	);
	CREATE INDEX takedown_status ON takedown_requests(status, created_at);
	CREATE TABLE brush_strikes (
		id TEXT PRIMARY KEY,
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		severity TEXT NOT NULL CHECK (severity IN ('normal', 'severe', 'illegal')),
		reason TEXT NOT NULL,
		created_at INTEGER NOT NULL
	);
	CREATE INDEX strikes_user ON brush_strikes(user_id);`,
	// community-brush storage (S21-T02, lib/server/brush-store): uploads waiting in quarantine,
	// published packs, and their files stored once each by content hash; site-wide switches
	`CREATE TABLE site_flags (
		key TEXT PRIMARY KEY,
		value TEXT NOT NULL,
		updated_at INTEGER NOT NULL
	);
	CREATE TABLE brush_uploads (
		id TEXT PRIMARY KEY,
		user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
		filename TEXT NOT NULL,
		bytes INTEGER NOT NULL,
		status TEXT NOT NULL CHECK (status IN ('quarantined', 'published', 'refused', 'expired')),
		created_at INTEGER NOT NULL
	);
	CREATE INDEX uploads_status ON brush_uploads(status, created_at);
	CREATE INDEX uploads_user ON brush_uploads(user_id, created_at);
	CREATE TABLE brush_packs (
		id TEXT PRIMARY KEY,
		owner_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		name TEXT NOT NULL,
		licence TEXT NOT NULL CHECK (licence IN ('personal', 'commercial', 'cc0')),
		brushes INTEGER NOT NULL,
		bytes INTEGER NOT NULL,
		created_at INTEGER NOT NULL
	);
	CREATE INDEX packs_owner ON brush_packs(owner_id);
	CREATE TABLE brush_blobs (
		hash TEXT PRIMARY KEY,
		ext TEXT NOT NULL,
		bytes INTEGER NOT NULL,
		created_at INTEGER NOT NULL
	);
	CREATE TABLE brush_pack_files (
		pack_id TEXT NOT NULL REFERENCES brush_packs(id) ON DELETE CASCADE,
		path TEXT NOT NULL,
		hash TEXT NOT NULL REFERENCES brush_blobs(hash),
		PRIMARY KEY (pack_id, path)
	);
	CREATE INDEX pack_files_hash ON brush_pack_files(hash);`,
	// community-brush safety (S21-T06, lib/server/csam.ts): uploads held for a person to
	// review, and cases of known child-abuse material (kept when the account is deleted)
	`CREATE TABLE brush_holds (
		upload_id TEXT PRIMARY KEY REFERENCES brush_uploads(id) ON DELETE CASCADE,
		reason TEXT NOT NULL,
		created_at INTEGER NOT NULL
	);
	CREATE TABLE csam_cases (
		id TEXT PRIMARY KEY,
		user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
		user_email TEXT NOT NULL,
		ip TEXT NOT NULL,
		filename TEXT NOT NULL,
		bytes INTEGER NOT NULL,
		matched TEXT NOT NULL,
		evidence_key TEXT NOT NULL,
		created_at INTEGER NOT NULL,
		reported_at INTEGER,
		report_ref TEXT
	);`,
	// a creator's Donate link (S21-T07): checked and rebuilt by cleanDonateLink
	`ALTER TABLE users ADD COLUMN donate_url TEXT;`,
	// an upload's converted pack size, counted against its account's space while it waits
	// for its checks (S21-T08)
	`ALTER TABLE brush_uploads ADD COLUMN pack_bytes INTEGER NOT NULL DEFAULT 0;`,
	// publishing, review and reports (S21-T09, lib/server/brush-publish.ts): a pack's words and
	// whether it shows; an upload's details while it waits for review; reports on packs
	`ALTER TABLE brush_packs ADD COLUMN description TEXT NOT NULL DEFAULT '';
	ALTER TABLE brush_packs ADD COLUMN tags TEXT NOT NULL DEFAULT '[]';
	ALTER TABLE brush_packs ADD COLUMN status TEXT NOT NULL DEFAULT 'live' CHECK (status IN ('live', 'hidden'));
	ALTER TABLE brush_packs ADD COLUMN upload_id TEXT;
	ALTER TABLE brush_uploads ADD COLUMN details TEXT;
	CREATE INDEX packs_live ON brush_packs(status, created_at);
	CREATE TABLE brush_reports (
		reporter_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		pack_id TEXT NOT NULL REFERENCES brush_packs(id) ON DELETE CASCADE,
		reason TEXT NOT NULL,
		created_at INTEGER NOT NULL,
		PRIMARY KEY (reporter_id, pack_id)
	);`,
	// brushes that follow the account (S21-T10, lib/server/brush-library.ts): favourites, and
	// the desktop app linked to an account (a code approved on the website, then a token)
	`CREATE TABLE brush_favourites (
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		pack_id TEXT NOT NULL REFERENCES brush_packs(id) ON DELETE CASCADE,
		created_at INTEGER NOT NULL,
		PRIMARY KEY (user_id, pack_id)
	);
	CREATE TABLE app_links (
		code TEXT PRIMARY KEY,
		poll_hash TEXT NOT NULL UNIQUE,
		name TEXT NOT NULL,
		user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
		created_at INTEGER NOT NULL
	);
	CREATE TABLE app_tokens (
		id TEXT PRIMARY KEY,
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		name TEXT NOT NULL,
		created_at INTEGER NOT NULL,
		last_used_at INTEGER
	);
	CREATE INDEX app_tokens_user ON app_tokens(user_id);`,
	// packs removed while someone had them favourited (S21-T11): their libraries tell the app
	// to drop them and say why
	`CREATE TABLE brush_removals (
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		pack_id TEXT NOT NULL,
		name TEXT NOT NULL,
		removed_by TEXT NOT NULL CHECK (removed_by IN ('creator', 'krayumi')),
		removed_at INTEGER NOT NULL,
		PRIMARY KEY (user_id, pack_id)
	);`,
	// each pack's signature (S21-T12, lib/server/pack-sign.ts)
	`ALTER TABLE brush_packs ADD COLUMN signature TEXT;
	ALTER TABLE brush_packs ADD COLUMN key_id TEXT;`,
	// watching community brushes (S21-T13, lib/server/brush-watch.ts): every upload try, and a
	// log of every moderation action (no foreign keys: it outlives what it names)
	`CREATE TABLE brush_attempts (
		user_id TEXT NOT NULL,
		at INTEGER NOT NULL
	);
	CREATE INDEX attempts_at ON brush_attempts(at);
	CREATE INDEX attempts_user ON brush_attempts(user_id, at);
	CREATE TABLE moderation_log (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		at INTEGER NOT NULL,
		actor TEXT NOT NULL,
		action TEXT NOT NULL,
		target TEXT NOT NULL,
		reason TEXT NOT NULL DEFAULT ''
	);
	CREATE INDEX modlog_at ON moderation_log(at);`,
	// email verification and two-step sign-in (S21-T15, lib/server/two-factor.ts,
	// lib/server/email-verify.ts); accounts Google made are verified already
	`ALTER TABLE users ADD COLUMN email_verified_at INTEGER;
	ALTER TABLE users ADD COLUMN totp_secret TEXT;
	ALTER TABLE users ADD COLUMN totp_enabled_at INTEGER;
	ALTER TABLE users ADD COLUMN totp_last_step INTEGER;
	UPDATE users SET email_verified_at = created_at WHERE google_id IS NOT NULL AND email IS NOT NULL;
	CREATE TABLE email_tokens (
		id TEXT PRIMARY KEY,
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		email TEXT NOT NULL,
		expires_at INTEGER NOT NULL
	);
	CREATE TABLE recovery_codes (
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		code_hash TEXT NOT NULL,
		used_at INTEGER,
		PRIMARY KEY (user_id, code_hash)
	);
	CREATE TABLE login_challenges (
		id TEXT PRIMARY KEY,
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		next TEXT NOT NULL,
		tries INTEGER NOT NULL DEFAULT 0,
		expires_at INTEGER NOT NULL
	);`,
	// passkeys beside the authenticator app, and changing the account's email (#766,
	// lib/server/passkeys.ts, lib/server/email-verify.ts)
	`ALTER TABLE email_tokens ADD COLUMN kind TEXT NOT NULL DEFAULT 'verify' CHECK (kind IN ('verify', 'change'));
	ALTER TABLE login_challenges ADD COLUMN passkey_challenge TEXT;
	CREATE TABLE passkeys (
		id TEXT PRIMARY KEY,
		user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
		public_key BLOB NOT NULL,
		counter INTEGER NOT NULL DEFAULT 0,
		transports TEXT NOT NULL DEFAULT '[]',
		name TEXT NOT NULL DEFAULT '',
		created_at INTEGER NOT NULL,
		last_used_at INTEGER
	);
	CREATE INDEX passkeys_user ON passkeys(user_id);
	CREATE TABLE passkey_setups (
		user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
		challenge TEXT NOT NULL,
		expires_at INTEGER NOT NULL
	);`,
	// each community brush's stroke picture, drawn by the converter with the app's engine
	// (#757): shown on the pack's page; made by the site, so not in the pack or its bytes
	`CREATE TABLE brush_pack_previews (
		pack_id TEXT NOT NULL REFERENCES brush_packs(id) ON DELETE CASCADE,
		brush INTEGER NOT NULL,
		hash TEXT NOT NULL REFERENCES brush_blobs(hash),
		PRIMARY KEY (pack_id, brush)
	);
	CREATE INDEX pack_previews_hash ON brush_pack_previews(hash);`
];

export function openDb(path: string): DB {
	if (path !== ':memory:') mkdirSync(dirname(path), { recursive: true });
	const db = new Database(path);
	db.pragma('journal_mode = WAL');
	db.pragma('foreign_keys = ON');
	const version = db.pragma('user_version', { simple: true }) as number;
	for (let v = version; v < MIGRATIONS.length; v++) {
		db.transaction(() => {
			db.exec(MIGRATIONS[v]);
			db.pragma(`user_version = ${v + 1}`);
		})();
	}
	return db;
}

let db: DB | undefined;

/** The app database. `DATABASE_PATH` (default: <repo>/data/krayumi.db, git-ignored). */
export function getDb(): DB {
	db ??= openDb(DATABASE_PATH || defaultPath());
	return db;
}

/** The default file, kept from before the rename: the old one (and its -wal/-shm) is
 * moved to the new name the first time, when there's no new one yet. */
function defaultPath(): string {
	const now = resolve(process.cwd(), '../../data/krayumi.db');
	const LEGACY_DB = resolve(process.cwd(), '../../data/pencilpilot.db');
	if (!existsSync(now) && existsSync(LEGACY_DB))
		for (const end of ['', '-wal', '-shm'])
			if (existsSync(LEGACY_DB + end)) renameSync(LEGACY_DB + end, now + end);
	return now;
}
