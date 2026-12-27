// Early betas for subscribers (S17-T09): a version offered on the early channel goes to
// everyone [`HEAD_START_DAYS`] days later, by itself. Run daily by the "Early betas to
// everyone" workflow: `node early-to-everyone.mjs early.json beta.json` prints whether the
// early channel's version should go out now ("yes" or "no: why").
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

/** How long subscribers have a version first (the owner's choice, 2026-12-23). */
export const HEAD_START_DAYS = 7;

/** Orders two versions as semver does (0.1.1-beta.9 < 0.1.1-beta.10 < 0.1.1). */
export function compare(a, b) {
	const parts = (v) => {
		const m = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/.exec(String(v ?? ''));
		if (!m) throw new Error(`not a version: ${v}`);
		return { n: m.slice(1, 4).map(Number), pre: m[4]?.split('.') ?? null };
	};
	const [x, y] = [parts(a), parts(b)];
	for (let i = 0; i < 3; i++) if (x.n[i] !== y.n[i]) return Math.sign(x.n[i] - y.n[i]);
	if (!x.pre || !y.pre) return x.pre === y.pre ? 0 : x.pre ? -1 : 1;
	for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
		const [p, q] = [x.pre[i], y.pre[i]];
		if (p === undefined || q === undefined) return p === undefined ? -1 : 1;
		if (p === q) continue;
		const [np, nq] = [/^\d+$/.test(p), /^\d+$/.test(q)];
		if (np && nq) return Math.sign(Number(p) - Number(q));
		if (np !== nq) return np ? -1 : 1;
		return p < q ? -1 : 1;
	}
	return 0;
}

/** Whether the early channel's version goes to everyone now, and why not. */
export function due(early, beta, now = Date.now()) {
	if (!early?.version) return { yes: false, why: 'nothing on the early channel' };
	if (beta?.version && compare(early.version, beta.version) <= 0)
		return { yes: false, why: `everyone has ${beta.version} already` };
	const out = Date.parse(early.pub_date ?? '');
	if (!Number.isFinite(out)) return { yes: false, why: 'the early version has no date' };
	const left = out + HEAD_START_DAYS * 86_400_000 - now;
	if (left > 0)
		return {
			yes: false,
			why: `${early.version} is subscribers' for ${Math.ceil(left / 86_400_000)} more day(s)`
		};
	return { yes: true, why: early.version };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
	const read = (f) => {
		try {
			return JSON.parse(readFileSync(f, 'utf8'));
		} catch {
			return null;
		}
	};
	const r = due(read(process.argv[2]), read(process.argv[3]));
	console.log(r.yes ? 'yes' : `no: ${r.why}`);
}
