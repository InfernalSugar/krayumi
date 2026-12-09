import { defineEnvVars } from '@sveltejs/kit/env';

const optional = (value: string | undefined) => value || undefined;

/** Server-side configuration (read from the environment / .env when the app starts). */
export const variables = defineEnvVars({
	DATABASE_PATH: {
		schema: optional,
		description: 'SQLite file for accounts + synced progress. Default: <repo>/data/krayumi.db'
	},
	GOOGLE_CLIENT_ID: {
		schema: optional,
		description: 'Google OAuth client id. Google sign-in is hidden unless both Google vars are set.'
	},
	GOOGLE_CLIENT_SECRET: {
		schema: optional,
		description: 'Google OAuth client secret.'
	},
	COMMUNITY: {
		schema: optional,
		description:
			'Set to "on" to enable community critique (sharing + peer judging). Off by default.'
	},
	// The app's updates (lib/server/updates, served by server.js in front of the site)
	UPDATES_DIR: {
		schema: optional,
		description: "Where the app's updates are kept on disk. Default: <repo>/data/updates"
	},
	UPDATES_TOKEN: {
		schema: optional,
		description:
			'The token the Release workflow uploads updates with (its UPDATES_TOKEN secret). Uploads are off without it.'
	},
	UPDATES_ORIGIN: {
		schema: optional,
		description:
			"The site's public address for update download links, e.g. https://krayumi.com (default: ORIGIN, else the request's host)"
	},
	UPDATES_KEEP: {
		schema: optional,
		description:
			'How many releases the orphan sweep keeps (the newest, plus the current one). Default: 3'
	},
	// Bug reports from the app (lib/server/bug-report.ts, POST /api/bug-report)
	BUGS_GITHUB_TOKEN: {
		schema: optional,
		description:
			'A fine-grained GitHub token with Issues read/write on the repository. Bug reports are refused (503) without it.'
	},
	BUGS_GITHUB_REPO: {
		schema: optional,
		description: 'Where bug reports are filed, "owner/name". Default: InfernalSugar/krayumi'
	},
	BUGS_NOTIFY_URL: {
		schema: optional,
		description:
			"Optional: a URL that gets a JSON POST for each new report (the owner's notification; where it goes is decided later)"
	},
	TAKEDOWN_NOTIFY_URL: {
		schema: optional,
		description:
			"Optional: a URL that gets a JSON POST (just the request's id) for each new community-brush takedown request"
	},
	BRUSH_UPLOADS: {
		schema: optional,
		description:
			'Set to "on" to accept community-brush uploads (POST /api/community/brushes/upload). Off until every S21 check exists.'
	},
	BRUSH_CONVERT_BIN: {
		schema: optional,
		description:
			'The brush converter program (crates/brush-convert). Default: <repo>/target/release (or debug)/krayumi-brush-convert. Uploads are refused without it'
	},
	CLAMD_SOCKET: {
		schema: optional,
		description:
			'ClamAV daemon socket for scanning brush uploads, e.g. /run/clamav/clamd.ctl. Uploads are refused without a scanner'
	},
	CLAMD_HOST: {
		schema: optional,
		description: 'ClamAV daemon host when it listens on TCP instead (keep it on localhost)'
	},
	CLAMD_PORT: {
		schema: optional,
		description: 'ClamAV daemon TCP port. Default: 3310'
	},
	CSAM_HASH_LIST: {
		schema: optional,
		description:
			'File of known child-abuse material hashes (MD5/SHA-1/SHA-256 hex, one a line) every brush upload is matched against. Uploads are refused without it (deploy/csam/README.md)'
	},
	R2_EVIDENCE_BUCKET: {
		schema: optional,
		description:
			'Locked bucket for preserved evidence (never public, never swept). Default: krayumi-evidence'
	},
	ADMIN_EMAILS: {
		schema: optional,
		description:
			"Comma-separated emails of the accounts that may use the owner's screens (the brush review queue at /admin/brushes)"
	},
	BRUSH_SIGNING_KEY_FILE: {
		schema: optional,
		description:
			"The site's Ed25519 key that signs community packs (PKCS#8 PEM; scripts/brush-signing-key.mjs). Nothing is published without it"
	},
	BRUSH_ALARM_SITE_PER_HOUR: {
		schema: optional,
		description:
			'Tell the owner when the site gets this many brush upload tries in an hour. Default: 120'
	},
	BRUSH_ALARM_ACCOUNT_PER_HOUR: {
		schema: optional,
		description:
			'Tell the owner when one account tries this many brush uploads in an hour. Default: 12'
	},
	SMTP_URL: {
		schema: optional,
		description:
			'Where the site sends email (verification links, account change notes), e.g. smtps://user:pass@smtp.example.com:465'
	},
	MAIL_FROM: {
		schema: optional,
		description: "The site's emails' sender. Default: Krayumi <no-reply@krayumi.com>"
	},
	EMAIL_OUTBOX_DIR: {
		schema: optional,
		description:
			'Instead of sending: each email written to this folder as JSON (development and tests)'
	},
	AUTH_IP_LIMIT: {
		schema: optional,
		description: 'Sign-in tries per address before waiting (default 30). For the e2e site only'
	},
	R2_ACCOUNT_ID: {
		schema: optional,
		description:
			'Cloudflare account id for community-brush storage (R2). With the two R2 keys set, brushes go to R2; otherwise to folders on disk (BRUSH_STORE_DIR)'
	},
	R2_ACCESS_KEY_ID: {
		schema: optional,
		description: 'R2 API token access key id (Object Read & Write on the two brush buckets only)'
	},
	R2_SECRET_ACCESS_KEY: {
		schema: optional,
		description: 'R2 API token secret'
	},
	R2_PUBLIC_BUCKET: {
		schema: optional,
		description: 'Bucket for published brush files. Default: krayumi-brushes'
	},
	R2_QUARANTINE_BUCKET: {
		schema: optional,
		description: 'Private bucket for uploads being checked. Default: krayumi-brush-quarantine'
	},
	BRUSH_STORE_DIR: {
		schema: optional,
		description:
			'Folder for brush storage when R2 is not set (development). Default: <repo>/data/brush-store'
	},
	BRUSH_CDN_URL: {
		schema: optional,
		description:
			'Public address of the published brush files, e.g. https://brushes.krayumi.com. Default without R2: /brush-files (served by this site)'
	},
	BRUSH_UPLOADS_PAUSED: {
		schema: optional,
		description: 'Set to "1" to pause community-brush uploads whatever the database says'
	},
	BRUSH_STORE_ALERT_MB: {
		schema: optional,
		description:
			'Tell the owner (BRUSH_NOTIFY_URL) when brush storage passes this many MB. Default: 8000'
	},
	BRUSH_STORE_MAX_MB: {
		schema: optional,
		description:
			'Pause uploads by themselves when brush storage passes this many MB. Default: 50000'
	},
	BRUSH_NOTIFY_URL: {
		schema: optional,
		description: 'Optional: a URL that gets a JSON POST when brush storage passes the alert line'
	},
	REF_SERVICE_URL: {
		schema: optional,
		description:
			'Where the ref-service runs (NSFW guard for shared drawings). Default: http://127.0.0.1:8787'
	}
});
