import { drillsReady } from '#lib/drills.js';
import type { PageLoad } from './$types';

/** The previews are drawn by the drills' WebAssembly: ready before the page renders. */
export const load: PageLoad = async () => {
	await drillsReady();
	return {};
};
