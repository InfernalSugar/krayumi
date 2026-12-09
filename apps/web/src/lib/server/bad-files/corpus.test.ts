import { describe, expect, it } from 'vitest';
import { createHash } from 'node:crypto';
import { checkIntake } from '../brush-intake';
import { convertUpload, converterPath, innerHashes } from '../brush-convert';
import { checkPack } from '../pack-check';
import { hashesOf, knownMatch, parseHashList } from '../csam';
import { checkText } from '../../community/text-check';
import { EICAR, KNOWN_MARKER, badFiles, goodFiles, type Stage } from './corpus';

// The whole corpus through the checks, in the upload endpoint's order (S21-T14). CI builds
// the converter, so there every stage runs; a machine without it can't pass this.
const bin = converterPath();
const LIST = parseHashList(createHash('sha256').update(KNOWN_MARKER).digest('hex'));

/** Where a file is stopped: the first check that turns it away, or null when none does. */
async function stoppedAt(name: string, bytes: Uint8Array): Promise<Stage | null> {
	const inside = bin ? await innerHashes(bin, bytes) : [];
	if (knownMatch(LIST, [hashesOf(bytes), ...(inside ?? [])])) return 'known';
	if (!checkIntake(name, bytes).ok) return 'intake';
	// (the stand-in for ClamAV: it finds EICAR, as ClamAV does inside archives too)
	if (Buffer.from(bytes).includes(EICAR)) return 'virus';
	if (!bin) throw new Error('the brush converter is needed: cargo build -p krayumi-brush-convert');
	const c = await convertUpload(bin, name, bytes, 51);
	if (!c.ok) return 'converter';
	if (c.pack.names.length > 50 || checkPack(c.pack.files, 50)) return 'converter';
	if (c.pack.names.some((n) => checkText(n, 'name', { required: true }))) return 'converter';
	return null;
}

const ORDER: Stage[] = ['known', 'intake', 'virus', 'converter'];

describe('the bad-file corpus', () => {
	it.each(badFiles().map((f) => [f.why, f] as const))('refuses %s', async (_, f) => {
		const at = await stoppedAt(f.name, f.bytes);
		expect(at, `${f.name} got through every check`).not.toBeNull();
		// stopped no later than the check that must stop it
		expect(ORDER.indexOf(at!)).toBeLessThanOrEqual(ORDER.indexOf(f.stop));
	});
	it.each(goodFiles().map((f) => [f.name, f] as const))(
		'lets the good %s through',
		async (_, f) => {
			expect(await stoppedAt(f.name, f.bytes)).toBeNull();
		}
	);
	it('covers every kind the plan names', () => {
		const whys = badFiles()
			.map((f) => f.why)
			.join(' | ');
		for (const kind of [
			'zip bomb',
			'path climbing out',
			'polyglot',
			'EICAR',
			'.abr',
			'called a picture',
			'known-abuse'
		])
			expect(whys).toContain(kind);
	});
});
