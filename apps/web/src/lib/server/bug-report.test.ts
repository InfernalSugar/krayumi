import { describe, expect, it, vi } from 'vitest';
import {
	BugReportError,
	MAX_TEXT,
	MAX_TITLE,
	cleanReport,
	defuse,
	fileReport,
	issueFor
} from './bug-report';

const good = {
	title: 'Undo  lost my stroke',
	what: 'I drew a line\r\nand pressed undo twice.',
	steps: '',
	app: { version: '0.1.0-beta.3', os: 'CachyOS', secret: 'dropped', gpu: 42 }
};

describe('cleanReport', () => {
	it('keeps a report, trimmed and with plain line endings', () => {
		const r = cleanReport(good)!;
		expect(r.title).toBe('Undo lost my stroke');
		expect(r.what).toBe('I drew a line\nand pressed undo twice.');
		// only the named app fields, strings only
		expect(r.app).toEqual({ version: '0.1.0-beta.3', os: 'CachyOS' });
	});

	it('refuses what is not a report', () => {
		expect(cleanReport(null)).toBeNull();
		expect(cleanReport('hi')).toBeNull();
		expect(cleanReport({ title: 'ok title', what: '' })).toBeNull();
		expect(cleanReport({ title: '', what: 'something broke' })).toBeNull();
	});

	it('caps the lengths and takes control characters out', () => {
		const r = cleanReport({
			title: 'x'.repeat(500),
			what: 'a\u0007b' + 'y'.repeat(MAX_TEXT * 2)
		})!;
		expect(r.title.length).toBe(MAX_TITLE);
		expect(r.what.length).toBeLessThanOrEqual(MAX_TEXT);
		expect(r.what.startsWith('ab')).toBe(true);
	});
});

describe('defuse', () => {
	it('stops mentions, issue links, images and HTML', () => {
		const out = defuse('@octocat see #12 ![x](http://e/a.png) <img src=x>');
		expect(out).not.toMatch(/@octocat/);
		expect(out).not.toMatch(/#12/);
		expect(out).not.toMatch(/!\[/);
		expect(out).not.toMatch(/<img/);
		// it still reads the same
		expect(out.replace(/‍/g, '')).toBe('@octocat see #12 ![x](http://e/a.png) &lt;img src=x&gt;');
	});
});

describe('issueFor', () => {
	it('quotes what was typed and lists the app', () => {
		const i = issueFor(cleanReport({ ...good, steps: 'Draw\nUndo twice' })!);
		expect(i.title).toBe('Bug report: Undo lost my stroke');
		expect(i.labels).toEqual(['bug', 'user-report']);
		expect(i.body).toContain('> I drew a line\n> and pressed undo twice.');
		expect(i.body).toContain('### How to make it happen again');
		expect(i.body).toContain('| version | 0.1.0-beta.3 |');
	});

	it('leaves out empty parts', () => {
		const i = issueFor(cleanReport({ title: 'abc', what: 'def' })!);
		expect(i.body).not.toContain('How to make it happen again');
		expect(i.body).not.toContain('### The app');
		expect(i.body).not.toContain('log');
	});

	it('folds the log away as code, its newest lines when too long', () => {
		const log = '    1.0 s  WARN   slow frames: 3 over 33 ms ~~~ @someone\n'.repeat(400);
		const r = cleanReport({ ...good, log })!;
		expect(r.log.length).toBeLessThanOrEqual(12_000);
		expect(log.trim().endsWith(r.log.slice(-40))).toBe(true);
		const i = issueFor(r);
		expect(i.body).toContain('<details><summary>The app’s log</summary>');
		expect(i.body).toContain('~~~text\n');
		// (the log can't close the block it's in)
		expect(i.body.match(/~~~/g)!.length).toBe(2);
	});
});

describe('fileReport', () => {
	const report = cleanReport(good)!;
	const issue = { number: 501, html_url: 'https://github.com/o/r/issues/501' };

	it('files the issue with the token, then tells the owner', async () => {
		const fetcher = vi.fn(async (url: string | URL | Request) =>
			String(url).startsWith('https://api.github.com')
				? new Response(JSON.stringify(issue), { status: 201 })
				: new Response('ok')
		);
		const filed = await fileReport(
			report,
			{ token: 't0k', repo: 'o/r', notifyUrl: 'https://notify.example/x' },
			fetcher as unknown as typeof fetch
		);
		expect(filed).toEqual({ number: 501, url: issue.html_url });
		const [url, init] = fetcher.mock.calls[0] as unknown as [string, RequestInit];
		expect(url).toBe('https://api.github.com/repos/o/r/issues');
		expect((init.headers as Record<string, string>).Authorization).toBe('Bearer t0k');
		expect(JSON.parse(init.body as string).labels).toEqual(['bug', 'user-report']);
		const [nurl, ninit] = fetcher.mock.calls[1] as unknown as [string, RequestInit];
		expect(nurl).toBe('https://notify.example/x');
		const n = JSON.parse(ninit.body as string);
		expect(n).toMatchObject({ kind: 'bug-report', number: 501, url: issue.html_url });
		// the notification carries the title, never what was typed beyond it
		expect(ninit.body).not.toContain('pressed undo');
	});

	it('works without a notification address', async () => {
		const fetcher = vi.fn(async () => new Response(JSON.stringify(issue), { status: 201 }));
		await fileReport(report, { token: 't', repo: 'o/r' }, fetcher as unknown as typeof fetch);
		expect(fetcher).toHaveBeenCalledTimes(1);
	});

	it('a failed notification still files the report', async () => {
		let n = 0;
		const fetcher = vi.fn(async () => {
			if (n++ === 0) return new Response(JSON.stringify(issue), { status: 201 });
			throw new Error('down');
		});
		const filed = await fileReport(
			report,
			{ token: 't', repo: 'o/r', notifyUrl: 'https://n.example' },
			fetcher as unknown as typeof fetch
		);
		expect(filed.number).toBe(501);
	});

	it('refuses without a token, and says when GitHub refuses', async () => {
		await expect(fileReport(report, { repo: 'o/r' })).rejects.toMatchObject({ status: 503 });
		const fetcher = vi.fn(async () => new Response('no', { status: 401 }));
		await expect(
			fileReport(report, { token: 't', repo: 'o/r' }, fetcher as unknown as typeof fetch)
		).rejects.toBeInstanceOf(BugReportError);
		await expect(
			fileReport(report, { token: 't', repo: 'bad repo' }, fetcher as unknown as typeof fetch)
		).rejects.toMatchObject({ status: 500 });
	});
});
