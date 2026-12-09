/**
 * Sending the site's emails (S21-T15): sign-up verification, and notes when a Donate link
 * or a password changes.
 *
 * - **SMTP_URL** (e.g. `smtps://user:pass@smtp.example.com:465`): sent for real, from
 *   MAIL_FROM (default `Krayumi <no-reply@krayumi.com>`).
 * - **EMAIL_OUTBOX_DIR** instead: each email written there as JSON (development and tests).
 * - Neither: nothing can be sent, and what needs an email says so (sign-up still works; the
 *   email waits to be verified).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { randomUUID } from 'node:crypto';

export interface Mail {
	to: string;
	subject: string;
	text: string;
}

/** Sends `m`; false when it couldn't be (no way to send set up, or the server said no). */
export async function sendMail(m: Mail, env = process.env): Promise<boolean> {
	if (env.EMAIL_OUTBOX_DIR) {
		mkdirSync(env.EMAIL_OUTBOX_DIR, { recursive: true });
		writeFileSync(
			join(env.EMAIL_OUTBOX_DIR, `${Date.now()}-${randomUUID()}.json`),
			JSON.stringify(m, null, 2)
		);
		return true;
	}
	if (!env.SMTP_URL) {
		console.error('email not sent: neither SMTP_URL nor EMAIL_OUTBOX_DIR is set');
		return false;
	}
	try {
		const nodemailer = await import('nodemailer');
		const t = nodemailer.createTransport(env.SMTP_URL);
		await t.sendMail({
			from: env.MAIL_FROM || 'Krayumi <no-reply@krayumi.com>',
			to: m.to,
			subject: m.subject,
			text: m.text
		});
		return true;
	} catch (e) {
		console.error('email not sent:', (e as Error).message);
		return false;
	}
}
