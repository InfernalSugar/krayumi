/**
 * Where community-brush files live (S21-T02): two object stores, the same interface.
 *
 * - **R2** in production: Cloudflare R2's S3 API, signed with aws4fetch. Chosen when
 *   R2_ACCOUNT_ID, R2_ACCESS_KEY_ID and R2_SECRET_ACCESS_KEY are set.
 * - **Folders on disk** otherwise (development, tests, or a box without R2):
 *   BRUSH_STORE_DIR (default <repo>/data/brush-store), one folder per bucket.
 *
 * Keys are plain paths ("blobs/ab/abcd….png"); the store never builds them from what a
 * person typed (see store.ts), so no key can climb out of its bucket.
 */
import { AwsClient } from 'aws4fetch';
import { mkdir, readFile, rm, writeFile, rename } from 'node:fs/promises';
import { dirname, join, resolve, sep } from 'node:path';
import { randomBytes } from 'node:crypto';

export interface PutOptions {
	contentType: string;
	cacheControl?: string;
	/** e.g. `attachment`: files are downloads, never pages (S21-T12) */
	contentDisposition?: string;
}

export interface ObjectStore {
	/** for logs and the setup check: "r2:<bucket>" or "fs:<folder>" */
	readonly name: string;
	put(key: string, bytes: Uint8Array, opts: PutOptions): Promise<void>;
	get(key: string): Promise<Uint8Array | null>;
	delete(key: string): Promise<void>;
}

/** Keys are made by store.ts only; this is the last guard. */
export function checkKey(key: string): string {
	if (!/^[a-z0-9][a-z0-9/._-]{0,250}$/.test(key) || key.includes('..') || key.includes('//'))
		throw new Error(`bad object key: ${key}`);
	return key;
}

export class FsObjectStore implements ObjectStore {
	readonly name: string;
	readonly #root: string;
	constructor(root: string) {
		this.#root = resolve(root);
		this.name = `fs:${this.#root}`;
	}
	#path(key: string) {
		const p = resolve(this.#root, checkKey(key));
		if (!p.startsWith(this.#root + sep)) throw new Error(`bad object key: ${key}`);
		return p;
	}
	async put(key: string, bytes: Uint8Array): Promise<void> {
		const p = this.#path(key);
		await mkdir(dirname(p), { recursive: true });
		// written whole or not at all
		const tmp = `${p}.${randomBytes(6).toString('hex')}.part`;
		await writeFile(tmp, bytes);
		await rename(tmp, p);
	}
	async get(key: string): Promise<Uint8Array | null> {
		try {
			return new Uint8Array(await readFile(this.#path(key)));
		} catch (e) {
			if ((e as NodeJS.ErrnoException).code === 'ENOENT') return null;
			throw e;
		}
	}
	async delete(key: string): Promise<void> {
		await rm(this.#path(key), { force: true });
	}
}

export interface R2Config {
	accountId: string;
	accessKeyId: string;
	secretAccessKey: string;
	bucket: string;
}

export class R2ObjectStore implements ObjectStore {
	readonly name: string;
	readonly #client: AwsClient;
	readonly #base: string;
	readonly #fetch: typeof fetch;
	constructor(cfg: R2Config, fetcher: typeof fetch = fetch) {
		if (!/^[a-f0-9]{32}$/.test(cfg.accountId)) throw new Error('R2_ACCOUNT_ID looks wrong');
		if (!/^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/.test(cfg.bucket))
			throw new Error(`bad R2 bucket name: ${cfg.bucket}`);
		this.name = `r2:${cfg.bucket}`;
		this.#client = new AwsClient({
			accessKeyId: cfg.accessKeyId,
			secretAccessKey: cfg.secretAccessKey,
			service: 's3',
			region: 'auto'
		});
		this.#base = `https://${cfg.accountId}.r2.cloudflarestorage.com/${cfg.bucket}/`;
		this.#fetch = fetcher;
	}
	async #send(method: string, key: string, init: RequestInit = {}): Promise<Response> {
		const req = await this.#client.sign(this.#base + checkKey(key), { method, ...init });
		return this.#fetch(req, { signal: AbortSignal.timeout(30_000) });
	}
	async put(key: string, bytes: Uint8Array, opts: PutOptions): Promise<void> {
		const headers: Record<string, string> = { 'Content-Type': opts.contentType };
		if (opts.cacheControl) headers['Cache-Control'] = opts.cacheControl;
		if (opts.contentDisposition) headers['Content-Disposition'] = opts.contentDisposition;
		const res = await this.#send('PUT', key, { body: bytes as BodyInit, headers });
		if (!res.ok) throw new Error(`R2 put ${key}: ${res.status}`);
	}
	async get(key: string): Promise<Uint8Array | null> {
		const res = await this.#send('GET', key);
		if (res.status === 404) return null;
		if (!res.ok) throw new Error(`R2 get ${key}: ${res.status}`);
		return new Uint8Array(await res.arrayBuffer());
	}
	async delete(key: string): Promise<void> {
		const res = await this.#send('DELETE', key);
		// S3 answers 204 whether or not the object was there
		if (!res.ok && res.status !== 404) throw new Error(`R2 delete ${key}: ${res.status}`);
	}
}

export interface StoreEnv {
	R2_ACCOUNT_ID?: string;
	R2_ACCESS_KEY_ID?: string;
	R2_SECRET_ACCESS_KEY?: string;
	R2_PUBLIC_BUCKET?: string;
	R2_QUARANTINE_BUCKET?: string;
	R2_EVIDENCE_BUCKET?: string;
	BRUSH_STORE_DIR?: string;
}

/** The stores: R2 when its keys are set, folders on disk otherwise. `evidence` is the locked
 * store for preserved evidence (S21-T06): private, never swept, never served. */
export function storesFromEnv(env: StoreEnv): {
	quarantine: ObjectStore;
	published: ObjectStore;
	evidence: ObjectStore;
} {
	const { R2_ACCOUNT_ID: accountId, R2_ACCESS_KEY_ID: id, R2_SECRET_ACCESS_KEY: secret } = env;
	if (accountId && id && secret) {
		const make = (bucket: string) =>
			new R2ObjectStore({ accountId, accessKeyId: id, secretAccessKey: secret, bucket });
		return {
			quarantine: make(env.R2_QUARANTINE_BUCKET || 'krayumi-brush-quarantine'),
			published: make(env.R2_PUBLIC_BUCKET || 'krayumi-brushes'),
			evidence: make(env.R2_EVIDENCE_BUCKET || 'krayumi-evidence')
		};
	}
	const root = env.BRUSH_STORE_DIR || resolve(process.cwd(), '../../data/brush-store');
	return {
		quarantine: new FsObjectStore(join(root, 'quarantine')),
		published: new FsObjectStore(join(root, 'published')),
		evidence: new FsObjectStore(join(root, 'evidence'))
	};
}
