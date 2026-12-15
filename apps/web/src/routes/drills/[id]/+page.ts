import { error } from '@sveltejs/kit';
import { drillById, drillsReady } from '#lib/drills.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ params }) => {
	if (!drillById(params.id)) error(404, 'No such drill');
	// (its targets are drawn by the drills' WebAssembly)
	await drillsReady();
	return { id: params.id };
};
