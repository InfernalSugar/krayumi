import { fail, redirect } from '@sveltejs/kit';
import { getDb } from '#lib/server/db.js';
import {
	clearSessionCookie,
	deleteUser,
	hashPassword,
	invalidateUserSessions,
	passwordProblem,
	signIn,
	verifyPassword
} from '#lib/server/auth.js';
import { quotaReport, quotaUse, tierOf } from '#lib/server/brush-quota.js';
import { appTokens, revokeAppToken } from '#lib/server/brush-library.js';
import { removeAllPacks } from '#lib/server/brush-removal.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { checkText, cleanDonateLink } from '#lib/community/text-check.js';
import type { Actions, PageServerLoad } from './$types';

export const load: PageServerLoad = ({ locals, url }) => {
	if (!locals.user) redirect(303, '/login?next=/account');
	const db = getDb();
	const count = (t: string) =>
		(
			db.prepare(`SELECT COUNT(*) AS n FROM ${t} WHERE user_id = ?`).get(locals.user!.id) as {
				n: number;
			}
		).n;
	const { created_at: created, donate_url: donate } = db
		.prepare('SELECT created_at, donate_url FROM users WHERE id = ?')
		.get(locals.user.id) as { created_at: number; donate_url: string | null };
	return {
		account: { ...locals.user, created, donate },
		counts: { attempts: count('attempts'), drills: count('drill_results') },
		brushes: quotaReport(quotaUse(db, locals.user.id), tierOf(db, locals.user.id)),
		apps: appTokens(db, locals.user.id),
		welcome: url.searchParams.has('welcome')
	};
};

export const actions: Actions = {
	rename: async ({ locals, request }) => {
		if (!locals.user) return fail(401);
		const name = String((await request.formData()).get('name') ?? '')
			.trim()
			.slice(0, 60);
		// (shown beside community brushes: the community text rules apply)
		const problem = checkText(name, 'name');
		if (problem) return fail(400, { failed: 'name', message: problem.message });
		getDb().prepare('UPDATE users SET name = ? WHERE id = ?').run(name, locals.user.id);
		return { saved: 'name' };
	},
	unlink: async ({ locals, request }) => {
		if (!locals.user) return fail(401);
		const id = String((await request.formData()).get('id') ?? '');
		revokeAppToken(getDb(), locals.user.id, id);
		return { saved: 'unlink' };
	},
	donate: async ({ locals, request }) => {
		if (!locals.user) return fail(401);
		const raw = String((await request.formData()).get('donate') ?? '').trim();
		let url: string | null = null;
		if (raw) {
			const c = cleanDonateLink(raw);
			if ('message' in c) return fail(400, { failed: 'donate', message: c.message, donate: raw });
			url = c.url;
		}
		getDb().prepare('UPDATE users SET donate_url = ? WHERE id = ?').run(url, locals.user.id);
		return { saved: 'donate' };
	},
	password: async ({ locals, request, cookies }) => {
		if (!locals.user) return fail(401);
		const f = await request.formData();
		const current = String(f.get('current') ?? '');
		const next = String(f.get('new') ?? '');
		const db = getDb();
		const row = db.prepare('SELECT password_hash FROM users WHERE id = ?').get(locals.user.id) as {
			password_hash: string | null;
		};
		if (row.password_hash && !(await verifyPassword(row.password_hash, current).catch(() => false)))
			return fail(400, { form: 'password', message: 'Your current password is wrong.' });
		const problem = passwordProblem(next, locals.user.email ?? '');
		if (problem) return fail(400, { form: 'password', message: problem });
		db.prepare('UPDATE users SET password_hash = ? WHERE id = ?').run(
			await hashPassword(next),
			locals.user.id
		);
		// sign out everywhere else
		invalidateUserSessions(db, locals.user.id);
		signIn(db, cookies, locals.user.id);
		return { saved: 'password' };
	},
	delete: async ({ locals, request, cookies }) => {
		if (!locals.user) return fail(401);
		const confirm = String((await request.formData()).get('confirm') ?? '');
		if (confirm !== 'DELETE')
			return fail(400, { form: 'delete', message: 'Type DELETE to confirm.' });
		// (their community packs go first, noted in their fans' libraries: S21-T11)
		removeAllPacks(getDb(), getBrushStore(), locals.user.id);
		deleteUser(getDb(), locals.user.id);
		clearSessionCookie(cookies);
		redirect(303, '/?deleted=1');
	}
};
