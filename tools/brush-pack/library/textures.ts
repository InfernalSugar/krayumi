/**
 * Pictures every pack may use: the Studio stamps and screentones, and the picture
 * textures already in the app (papers and tips from ambientCG, Leschge and Krita; see
 * apps/web/static/brushes/textures/manifest.json, ids `pic-…`). Packs add their own in
 * `PackDef.textures`.
 */
import { HALFTONES } from './halftones.ts';
import { STUDIO_STAMPS } from './stamps-studio.ts';
import type { TextureDef } from './recipes.ts';

export const SHARED_TEXTURES: TextureDef[] = [...STUDIO_STAMPS, ...HALFTONES];
