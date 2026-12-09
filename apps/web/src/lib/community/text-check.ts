/**
 * Text people write about community brushes: names, descriptions, tags, and the Donate link
 * (S21-T07, ADR-0018). Shared by the server (which decides) and the forms (which warn early).
 *
 * - **No links** anywhere in names, descriptions or tags: web addresses, domains, emails,
 *   invite links. The Donate button is the one link a creator gets.
 * - **No sexual, hateful or child-exploitation words, and no "made by AI" claims** (the
 *   community rules). Matched on whole words after undoing disguises: any case, accents,
 *   full-width and other look-alike letters, digits and symbols used as letters ("s3xy"),
 *   letters split by dots or spaces ("p.o.r.n"), invisible characters.
 * - **Plain and short:** no control or direction-changing characters, no spam-like runs.
 * - **Donate links are PayPal only** and are rebuilt from their parts, so nothing else can
 *   ride along.
 *
 * Brush words that sound alarming but aren't ("blood splatter", "gunmetal", "skin tones",
 * "bust sketch") are fine: the list is about what a brush page must never say.
 */

export const LIMITS = { name: 60, description: 1000, tag: 24, tags: 10 } as const;

export type TextProblem =
	| { code: 'link'; message: string }
	| { code: 'word'; message: string }
	| { code: 'spam'; message: string }
	| { code: 'length'; message: string }
	| { code: 'empty'; message: string };

/** Words never allowed, matched as whole words on the undisguised text. */
const BANNED: readonly string[] = [
	// sexual
	'porn',
	'porno',
	'pornography',
	'xxx',
	'nsfw',
	'hentai',
	'ecchi',
	'nude',
	'nudes',
	'naked',
	'nudity',
	'sex',
	'sexy',
	'sexual',
	'erotic',
	'erotica',
	'fetish',
	'bdsm',
	'boobs',
	'tits',
	'titties',
	'pussy',
	'penis',
	'dick',
	'cock',
	'vagina',
	'cum',
	'orgasm',
	'blowjob',
	'onlyfans',
	'rule34',
	'r34',
	'futanari',
	'ahegao',
	// child exploitation (also the coded terms abusers use)
	'loli',
	'lolicon',
	'shota',
	'shotacon',
	'pedo',
	'pedophile',
	'paedo',
	'paedophile',
	'pthc',
	'jailbait',
	'underage',
	'preteen',
	'csam',
	'childporn',
	'kiddie',
	// hate (slurs: spelled out so they can be matched, never shown)
	'nigger',
	'nigga',
	'faggot',
	'fag',
	'retard',
	'retarded',
	'tranny',
	'kike',
	'spic',
	'chink',
	'gook',
	'wetback',
	'raghead',
	'coon',
	'heil',
	'nazi',
	'swastika',
	'kkk',
	'1488',
	// made by AI (ADR-0003)
	'midjourney',
	'stablediffusion',
	'dalle',
	'novelai',
	'aiart',
	'aigenerated',
	'aimade'
];
/** Phrases, matched as two neighbouring words joined ("ai generated", "dall e"). */
const BANNED_PAIRS = new Set([
	'aigenerated',
	'aiart',
	'aimade',
	'stablediffusion',
	'childporn',
	'dalle',
	'rule34'
]);

/** Look-alikes and stand-ins → the letter they stand for. */
const STAND_INS: Record<string, string> = {
	'0': 'o',
	'1': 'i',
	'3': 'e',
	'4': 'a',
	'5': 's',
	'7': 't',
	'8': 'b',
	'@': 'a',
	$: 's',
	'!': 'i',
	'|': 'i',
	'€': 'e',
	а: 'a',
	е: 'e',
	о: 'o',
	р: 'p',
	с: 'c',
	х: 'x',
	у: 'y',
	і: 'i',
	ѕ: 's',
	ο: 'o',
	α: 'a',
	ν: 'v',
	τ: 't'
};

// (on purpose: these are the invisible and joining marks that get removed)
/* eslint-disable no-control-regex, no-misleading-character-class */
const INVISIBLE =
	/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b-\u200f\u202a-\u202e\u2060-\u206f\u3164\ufe00-\ufe0f\ufeff\uffa0]/g;
/* eslint-enable no-control-regex, no-misleading-character-class */

/** Text as a person reads it: look-alike forms folded, invisible characters gone. */
function fold(text: string): string {
	return text
		.normalize('NFKC')
		.replace(INVISIBLE, '')
		.toLowerCase()
		.normalize('NFD')
		.replace(/\p{M}+/gu, '');
}

/** The words a reader sees, as written and with every disguise undone, for matching. */
export function wordsOf(text: string): string[] {
	const folded = fold(text);
	const mapped = [...folded].map((c) => STAND_INS[c] ?? c).join('');
	const out: string[] = [];
	for (const plain of new Set([folded, mapped])) {
		const words = plain.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
		out.push(...words);
		// neighbouring words joined: "ai generated" → "aigenerated"
		for (let i = 0; i + 1 < words.length; i++) out.push(words[i] + words[i + 1]);
		// letters spaced or dotted out ("p o r n", "s.e.x"): runs of single letters joined
		let run = '';
		for (const w of [...words, '..']) {
			if (w.length === 1) run += w;
			else {
				if (run.length > 1) out.push(run);
				run = '';
			}
		}
	}
	return out;
}

const LINK = new RegExp(
	[
		'[a-z][a-z0-9+.-]*://', // any scheme
		'\\b(?:javascript|vbscript):|\\bdata:[a-z]+/|\\bmailto:\\S', // and the ones without //
		'\\bwww\\.',
		'[\\w.+-]+@[\\w-]+\\.[a-z]{2,}', // email
		'\\b(?:discord\\.gg|t\\.me|wa\\.me|bit\\.ly|tinyurl|linktr\\.ee)\\b',
		// a domain: name.tld with a common top-level domain
		'\\b[a-z0-9-]{2,63}(?:\\.|\\s?\\(dot\\)\\s?|\\s?\\[dot\\]\\s?|\\sdot\\s)(?:com|net|org|io|me|gg|ly|co|app|xyz|ru|cn|info|biz|site|online|shop|store|top|link|art|dev|tv|us|uk|de|fr|jp|br|in|to|cc|ae)\\b'
	].join('|'),
	'i'
);

/** What's wrong with a piece of text, or null. `what` names it in the message. */
export function checkText(
	text: string,
	what: 'name' | 'description' | 'tag',
	opts: { required?: boolean } = {}
): TextProblem | null {
	const shown = fold(text).trim();
	if (!shown)
		return opts.required ? { code: 'empty', message: `The ${what} can't be empty.` } : null;
	const max = what === 'name' ? LIMITS.name : what === 'tag' ? LIMITS.tag : LIMITS.description;
	if ([...text].length > max)
		return { code: 'length', message: `The ${what} can be at most ${max} characters.` };
	if (LINK.test(fold(text)))
		return {
			code: 'link',
			message: `Links aren't allowed in the ${what}. The Donate button is the one link a brush gets.`
		};
	const banned = new Set(BANNED);
	if (wordsOf(text).some((w) => banned.has(w) || BANNED_PAIRS.has(w)))
		return {
			code: 'word',
			message: `The ${what} uses a word the community rules don't allow.`
		};
	if (/(.)\1{7,}/u.test(shown) || /(\S{2,}?)\1{6,}/u.test(shown.replace(/\s+/g, '')))
		return { code: 'spam', message: `The ${what} looks like spam.` };
	if (what === 'tag' && !/^[\p{L}\p{N}][\p{L}\p{N} -]*$/u.test(shown))
		return { code: 'spam', message: 'Tags can only have letters, numbers, spaces and dashes.' };
	return null;
}

/** Tags tidied (folded, trimmed, deduplicated) and checked. */
export function checkTags(tags: string[]): { tags: string[] } | TextProblem {
	const out: string[] = [];
	for (const t of tags) {
		const tag = fold(t).trim().replace(/\s+/g, ' ');
		if (!tag) continue;
		const problem = checkText(tag, 'tag');
		if (problem) return problem;
		if (!out.includes(tag)) out.push(tag);
	}
	if (out.length > LIMITS.tags) return { code: 'length', message: `At most ${LIMITS.tags} tags.` };
	return { tags: out };
}

const PAYPAL_HOSTS = new Set(['paypal.me', 'www.paypal.me', 'paypal.com', 'www.paypal.com']);
const DONATE_PARAMS = ['hosted_button_id', 'business', 'currency_code'] as const;

/**
 * A Donate link, checked and rebuilt, or why not. Accepted:
 * - `paypal.me/<name>` (and `www.paypal.com/paypalme/<name>`), optionally with an amount;
 * - `www.paypal.com/donate` with `hosted_button_id` or `business` (and `currency_code`).
 * Always https, PayPal's own hosts only; nothing but these parts survives.
 */
export function cleanDonateLink(raw: string): { url: string } | { message: string } {
	const no = {
		message: 'Use your PayPal.me link (paypal.me/yourname) or a PayPal Donate button link.'
	};
	const text = raw.trim();
	// eslint-disable-next-line no-misleading-character-class
	if (!text || text.length > 300 || new RegExp(INVISIBLE.source).test(text)) return no;
	let u: URL;
	try {
		u = new URL(/^[a-z][a-z0-9+.-]*:/i.test(text) ? text : `https://${text}`);
	} catch {
		return no;
	}
	if (u.protocol !== 'https:' && u.protocol !== 'http:') return no;
	if (u.username || u.password || u.port || !PAYPAL_HOSTS.has(u.hostname)) return no;
	const parts = u.pathname.split('/').filter(Boolean);
	const name = /^[A-Za-z0-9]{1,20}$/;
	const amount = /^\d{1,6}(\.\d{1,2})?([A-Za-z]{3})?$/;
	// paypal.me/<name>[/<amount>], or paypal.com/paypalme/<name>[/<amount>]
	const me = u.hostname.endsWith('paypal.me')
		? parts
		: parts[0]?.toLowerCase() === 'paypalme'
			? parts.slice(1)
			: null;
	if (me && me.length >= 1 && me.length <= 2 && name.test(me[0]) && (!me[1] || amount.test(me[1])))
		return { url: `https://paypal.me/${me.join('/')}` };
	// paypal.com/donate?hosted_button_id=… or ?business=…
	if (
		u.hostname.endsWith('paypal.com') &&
		parts.length === 1 &&
		parts[0].toLowerCase() === 'donate'
	) {
		const kept = new URLSearchParams();
		for (const k of DONATE_PARAMS) {
			const v = u.searchParams.get(k);
			if (v === null) continue;
			const ok =
				k === 'hosted_button_id'
					? /^[A-Z0-9]{8,20}$/.test(v)
					: k === 'currency_code'
						? /^[A-Z]{3}$/.test(v)
						: /^([A-Z0-9]{8,20}|[\w.+-]{1,64}@[\w-]+(\.[\w-]+)+)$/.test(v);
			if (!ok) return no;
			kept.set(k, v);
		}
		if (!kept.has('hosted_button_id') && !kept.has('business')) return no;
		return { url: `https://www.paypal.com/donate/?${kept.toString()}` };
	}
	return no;
}
