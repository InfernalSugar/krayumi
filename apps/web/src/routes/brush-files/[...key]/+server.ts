import { error } from '@sveltejs/kit';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { FsObjectStore } from '#lib/server/brush-store/objects.js';
import { FILE_KINDS, type FileKind } from '#lib/server/brush-store/store.js';
import type { RequestHandler } from './$types';

/**
 * Published brush files when they're kept on this server's disk (development, or no R2).
 * With R2 they're served by Cloudflare from BRUSH_CDN_URL instead, and this answers 404.
 */
export const GET: RequestHandler = async ({ params }) => {
	const store = getBrushStore();
	if (!(store.published instanceof FsObjectStore)) error(404, 'Not found');
	const m = /^blobs\/[0-9a-f]{2}\/[0-9a-f]{64}\.(myb|png|json)$/.exec(params.key);
	if (!m) error(404, 'Not found');
	const bytes = await store.published.get(params.key);
	if (!bytes) error(404, 'Not found');
	const kind = FILE_KINDS[m[1] as FileKind];
	const headers: Record<string, string> = {
		'Content-Type': kind.contentType,
		'Cache-Control': 'public, max-age=31536000, immutable',
		// (never a page: nothing in a brush file may run, S21-T12)
		'Content-Security-Policy': "default-src 'none'; sandbox"
	};
	if ('contentDisposition' in kind) headers['Content-Disposition'] = kind.contentDisposition;
	return new Response(bytes as BodyInit, { headers });
};
