/**
 * The order packs are listed in (the picker's "Brush packs"). Each pack is its own file
 * here, named after the pack (`<pack id>.ts`, exporting `PACKS` with that one pack);
 * the tools find the files themselves, so a new pack needs no line here unless it
 * should be listed somewhere other than at the end (alphabetically). studio.ts is the
 * one file with several packs (the first six, merged in #374).
 */
export const ORDER: string[] = [
	// paint and wet media
	'watercolour-pro',
	'watercolour-fx',
	'ink-wash',
	'gouache-acrylic',
	'oil-impasto',
	// drawing and dry media
	'pencils-graphite',
	'coloured-pencils',
	'charcoal-conte',
	'pastels-crayons',
	'sketching-concept',
	// inking and lettering
	'pens-nibs',
	'fineliners-technical',
	'brush-pens-markers',
	'calligraphy-lettering',
	'comic-inking',
	// texture, shading and print
	'grain-shaders',
	'screentones',
	'hatching-stipple',
	'retro-print',
	'spray-graffiti',
	'grunge-distress',
	// nature and sky
	'botanical',
	'trees-foliage',
	'celestial',
	'weather-sky',
	'water-fluids',
	'animals-tracks',
	// decorative and fun
	'hearts-love',
	'holidays-seasonal',
	'geometric',
	'ornaments-frames',
	'food-sweets',
	'comic-fx',
	// effects and tools
	'hair-fur',
	'skin-portrait',
	'fire-smoke-light',
	'fabric-patterns',
	'pixel-retro',
	'blenders-erasers'
];
