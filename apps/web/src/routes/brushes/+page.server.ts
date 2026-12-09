import { error } from '@sveltejs/kit';
import { BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { livePacks } from '#lib/server/brush-publish.js';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = () => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	return {
		packs: livePacks(getDb()).map((p) => ({ ...p, tags: JSON.parse(p.tags) as string[] }))
	};
};
