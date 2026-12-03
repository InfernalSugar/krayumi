import { error, json } from '@sveltejs/kit';
import { BUGS_GITHUB_REPO, BUGS_GITHUB_TOKEN, BUGS_NOTIFY_URL } from '$app/env/private';
import {
	BugReportError,
	DEFAULT_REPO,
	MAX_BODY,
	cleanReport,
	fileReport
} from '#lib/server/bug-report.js';
import { RateLimiter } from '#lib/server/ratelimit.js';
import type { RequestHandler } from './$types';

/** 5 reports per address, one more every 10 minutes. */
const reportsByIp = new RateLimiter(5, 10 * 60 * 1000);

/** A bug report from the app: filed as a GitHub issue (lib/server/bug-report.ts). */
export const POST: RequestHandler = async ({ request, getClientAddress }) => {
	if (!reportsByIp.take(getClientAddress())) error(429, 'Too many reports. Try again later.');
	const text = await request.text();
	if (text.length > MAX_BODY) error(413, 'Report too long');
	let body: unknown;
	try {
		body = JSON.parse(text);
	} catch {
		error(400, 'Bad JSON');
	}
	const report = cleanReport(body);
	if (!report) error(400, 'A report needs a title and what happened');
	try {
		const filed = await fileReport(report, {
			token: BUGS_GITHUB_TOKEN,
			repo: BUGS_GITHUB_REPO || DEFAULT_REPO,
			notifyUrl: BUGS_NOTIFY_URL
		});
		return json({ ok: true, ...filed });
	} catch (e) {
		if (e instanceof BugReportError) error(e.status, e.message);
		throw e;
	}
};
