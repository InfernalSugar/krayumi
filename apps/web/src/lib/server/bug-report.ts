/**
 * Bug reports from the app (the native beta's bug button): each becomes a GitHub issue in
 * the project's repository, labelled `bug` and `user-report`, and the owner is told.
 *
 * - **Where:** POST /api/bug-report (routes/api/bug-report). The GitHub token stays here on
 *   the server (BUGS_GITHUB_TOKEN: a fine-grained token with Issues read / write on the
 *   repository, nothing else); the app never holds one.
 * - **Telling the owner:** GitHub already emails whoever watches the repository. On top of
 *   that, BUGS_NOTIFY_URL (when set) gets a small JSON POST for each report: where it goes
 *   (an email relay, ntfy, a Discord or Slack webhook…) is decided later; the payload names
 *   the issue and its title, nothing else the reporter typed beyond the title.
 * - **Public:** the repository is public, so the issue is too. The app says so before
 *   sending, and nothing private is attached: no email, no file paths, no project.
 * - **Abuse:** a size cap, a per-address rate limit (in the route), and mentions and
 *   images defused so a report can't ping people or load pictures from elsewhere.
 */

/** Longest fields accepted (characters). */
export const MAX_TITLE = 120;
export const MAX_TEXT = 6000;
export const MAX_DETAIL = 200;
/** The most of the app's log a report carries (the app sends its newest lines). */
export const MAX_LOG = 12_000;
/** Largest request body, bytes. */
export const MAX_BODY = 24_000;

/** What the app sends. */
export interface BugReport {
	title: string;
	/** what happened */
	what: string;
	/** how to make it happen again (optional) */
	steps: string;
	/** the app and the computer, as the person agreed to include (empty when they didn't) */
	app: Record<string, string>;
	/** the app's log, when the person attached it (empty when they didn't) */
	log: string;
}

/** The app's details accepted, by name (anything else is dropped). */
export const APP_FIELDS = [
	'app',
	'version',
	'platform',
	'os',
	'desktop',
	'gpu',
	'screen',
	'workspace',
	'tool'
] as const;

/** A report checked and trimmed, or null when it isn't one. */
export function cleanReport(body: unknown): BugReport | null {
	if (!body || typeof body !== 'object') return null;
	const b = body as Record<string, unknown>;
	const str = (v: unknown, max: number) =>
		typeof v === 'string' ? oneOrMoreLines(v).slice(0, max) : '';
	const title = str(b.title, MAX_TITLE).replace(/\s+/g, ' ').trim();
	const what = str(b.what, MAX_TEXT).trim();
	const steps = str(b.steps, MAX_TEXT).trim();
	if (title.length < 3 || what.length < 3) return null;
	const app: Record<string, string> = {};
	if (b.app && typeof b.app === 'object') {
		for (const k of APP_FIELDS) {
			const v = (b.app as Record<string, unknown>)[k];
			if (typeof v === 'string' && v.trim()) {
				app[k] = v.replace(/\s+/g, ' ').trim().slice(0, MAX_DETAIL);
			}
		}
	}
	// (the newest of it, when it's longer: the end is where things went wrong)
	const log = typeof b.log === 'string' ? oneOrMoreLines(b.log).slice(-MAX_LOG).trim() : '';
	return { title, what, steps, app, log };
}

/** Line endings made plain, control characters (but newlines and tabs) taken out. */
function oneOrMoreLines(s: string): string {
	return (
		s
			.replace(/\r\n?/g, '\n')
			// eslint-disable-next-line no-control-regex
			.replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, '')
	);
}

/**
 * Text that can't do anything on GitHub: `@name` and `#123` stop linking (a zero-width
 * joiner after the sign), images and HTML show as text.
 */
export function defuse(s: string): string {
	return s
		.replace(/@(?=[\w-])/g, '@‍')
		.replace(/#(?=\d)/g, '#‍')
		.replace(/!\[/g, '!‍[')
		.replace(/</g, '&lt;')
		.replace(/>/g, '&gt;');
}

/** The issue for a report: its title and Markdown body. */
export function issueFor(r: BugReport): { title: string; body: string; labels: string[] } {
	const quote = (s: string) =>
		defuse(s)
			.split('\n')
			.map((l) => `> ${l}`)
			.join('\n');
	const parts = ['_Sent from the app’s bug button._', '', '### What happened', '', quote(r.what)];
	if (r.steps) parts.push('', '### How to make it happen again', '', quote(r.steps));
	const rows = Object.entries(r.app);
	if (rows.length) {
		parts.push('', '### The app', '', '| | |', '|---|---|');
		for (const [k, v] of rows) parts.push(`| ${k} | ${defuse(v).replace(/\|/g, '\\|')} |`);
	}
	if (r.log) {
		// (folded away, as code: nothing in it links, pings or shows as HTML)
		const log = r.log.replace(/~{3,}/g, '~~').replace(/<\/details>/gi, '');
		parts.push(
			'',
			'<details><summary>The app’s log</summary>',
			'',
			'~~~text',
			log,
			'~~~',
			'',
			'</details>'
		);
	}
	return {
		title: `Bug report: ${defuse(r.title)}`,
		body: parts.join('\n'),
		labels: ['bug', 'user-report']
	};
}

export interface BugConfig {
	/** BUGS_GITHUB_TOKEN (unset: reports are refused with 503) */
	token?: string;
	/** BUGS_GITHUB_REPO, "owner/name" */
	repo: string;
	/** BUGS_NOTIFY_URL (unset: GitHub's own notifications only) */
	notifyUrl?: string;
}

export const DEFAULT_REPO = 'InfernalSugar/krayumi';

export class BugReportError extends Error {
	constructor(
		readonly status: number,
		message: string
	) {
		super(message);
	}
}

/** Files the issue, then tells the owner. Returns the issue's number and address. */
export async function fileReport(
	r: BugReport,
	cfg: BugConfig,
	fetcher: typeof fetch = fetch
): Promise<{ number: number; url: string }> {
	if (!cfg.token) throw new BugReportError(503, 'Bug reports are not set up on this server');
	if (!/^[\w.-]+\/[\w.-]+$/.test(cfg.repo)) throw new BugReportError(500, 'Bad BUGS_GITHUB_REPO');
	const res = await fetcher(`https://api.github.com/repos/${cfg.repo}/issues`, {
		method: 'POST',
		headers: {
			Accept: 'application/vnd.github+json',
			Authorization: `Bearer ${cfg.token}`,
			'X-GitHub-Api-Version': '2022-11-28',
			'Content-Type': 'application/json',
			'User-Agent': 'krayumi-bug-report'
		},
		body: JSON.stringify(issueFor(r))
	});
	if (!res.ok) {
		throw new BugReportError(502, `GitHub refused the issue (${res.status})`);
	}
	const issue = (await res.json()) as { number?: unknown; html_url?: unknown };
	if (typeof issue.number !== 'number' || typeof issue.html_url !== 'string') {
		throw new BugReportError(502, 'GitHub answered without an issue');
	}
	const filed = { number: issue.number, url: issue.html_url };
	if (cfg.notifyUrl) await notify(cfg.notifyUrl, r, filed, fetcher);
	return filed;
}

/** Tells the owner (best effort: a failed notification never fails the report). */
async function notify(
	url: string,
	r: BugReport,
	filed: { number: number; url: string },
	fetcher: typeof fetch
): Promise<void> {
	// (a chat webhook reads the title too: no @everyone, <!channel> or other pings in it)
	const text = `New bug report #${filed.number}: ${defuse(r.title).replace(/@/g, '@\u200b')}\n${filed.url}`;
	try {
		await fetcher(url, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			// (text and content: what ntfy-style, Slack and Discord webhooks each read)
			body: JSON.stringify({
				kind: 'bug-report',
				number: filed.number,
				url: filed.url,
				title: r.title,
				version: r.app.version ?? '',
				text,
				content: text
			}),
			signal: AbortSignal.timeout(5000)
		});
	} catch {
		/* the issue is filed; GitHub's own email still goes out */
	}
}
