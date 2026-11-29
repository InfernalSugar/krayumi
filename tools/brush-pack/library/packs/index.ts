/**
 * Every pack in the brush library, in the order the picker lists them. A new pack: add
 * its file here (one file a pack, exporting `PACKS`: one or more packs).
 */
import type { PackDef } from '../recipes.ts';
import { PACKS as studio } from './studio.ts';

export const ALL_PACKS: PackDef[] = [...studio];
