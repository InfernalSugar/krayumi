import { error, redirect } from '@sveltejs/kit';
import { BRUSH_UPLOADS } from '$app/env/private';
import { getDb } from '#lib/server/db.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { library } from '#lib/server/brush-library.js';
import type { PageServerLoad } from './$types';

export const load: PageServerLoad = ({ locals }) => {
	if (BRUSH_UPLOADS !== 'on') error(404, 'Not found');
	if (!locals.user) redirect(303, '/login?next=/brushes/library');
	const lib = library(getDb(), getBrushStore(), locals.user.id);
	const slim = (p: (typeof lib.published)[number]) => ({
		id: p.id,
		name: p.name,
		creator: p.creator,
		brushes: p.brushes,
		status: p.status
	});
	return { published: lib.published.map(slim), favourites: lib.favourites.map(slim) };
};
