# Licensing

| What | Licence |
|---|---|
| Code (`apps/`, `crates/`, `tools/`) | MIT (`/LICENSE`) |
| Teaching content (`content/rules`, `tips`, `lessons`) | CC BY-SA 4.0 |
| Reference images | Their original licence. Never committed; attribution shown on every draw/results screen |

Reference image rules and the source allow-list are in [ADR-0003](adr/0003-reference-images.md).
Each manifest entry needs: `id`, `category`, `source_url`, `author`, `licence`, `licence_url`, `approved`.

### Where Endless (live) pictures come from

| Source | Licences accepted | Credit on the site |
|---|---|---|
| Pixabay | Pixabay Content License | By *author* via Pixabay · licence |
| Openverse | CC0, Public Domain Mark, CC BY (never NC, ND or SA) from an allow-list of museums, NASA, the US National Park Service, the Smithsonian and Wikimedia Commons (photos only); never Flickr or other open-upload sites | Openverse's attribution text · via *provider* · licence |
| Art Institute of Chicago | public domain only (images CC0) | Artwork: *title*, *artist*, Art Institute of Chicago (public domain) |
| The Met | public domain only (Open Access, CC0) | Artwork: *title*, *artist*, The Metropolitan Museum of Art (public domain) |

Every live picture stores its source, author, author URL, page URL, licence, licence URL and
provider (plus Openverse's attribution text), and every screen that shows a reference shows its
credit. Pictures are downloaded to our server and re-encoded; they are never committed.

**Pexels** is not used: Pexels paused new API key issuance (2026-11). It can be added for the
photo categories when key issuance reopens (Pexels License, credit "Photo by *X* on Pexels").
**Unsplash** is not used (user decision).

Never commit API keys. Use `.env` locally (git-ignored) and GitHub Actions secrets in CI.

## Brushes and brush engine

| What | Source | Licence |
|---|---|---|
| Brush engine | [hokusai](https://github.com/reearth/hokusai) 0.3, a pure-Rust port of [libmypaint](https://github.com/mypaint/libmypaint) | MIT OR Apache-2.0 |
| Brush file readers (`apps/native/src/shell/engine/brushes/{plist,keyed,abr_desc}.rs`; the `.brush` keys in `procreate.rs`) | Ported from [ProCraft](https://github.com/bearcraft-studios/procraft) (© 2026 ArtCraft Team and the ProCraft contributors); each file keeps its notice | MIT OR Apache-2.0 |
| Brush pack (196 `.myb` brushes + preview images in `assets/brushes/`) | [mypaint-brushes](https://github.com/mypaint/mypaint-brushes) v2.0.2 | CC0-1.0 (per the pack's `Licenses.dep5`). Artists: the MyPaint team, David Revoy, Brien Dieterle, Guillaume Loussarévian, Ramón Miranda, Marcelo “Tanda” Cerviño |

The pack's build scripts are GPL-2+ and are **not** vendored. Regenerate the brush folder with
`node tools/brush-pack/build.mjs <extracted mypaint-brushes v2.0.2>`.

**Studio sets** (`studio-*` brushes, `packages/paint/src/studio-sets.ts`): Krayumi's own
brushes in the styles of popular iPad brush packs (watercolour washes, gouache, dry media,
lettering, shaders, stamps). They are **remade from scratch, not copied**: each is a CC0 brush
from the pack above with new settings, using textures already in the app (credited above and in
About) or pictures drawn from maths in `stamp-shapes.ts` and `halftones.ts`. No brush file,
shape or grain picture from Procreate, Brusher or any paid brush shop is used. A person's own
`.brush`/`.brushset` files can still be imported for their own use (kept in their browser, never
shipped).

**Brush library** (`tools/brush-pack/library`): the same rules. Every brush is a CC0 MyPaint
brush with new settings. Every picture it uses is either drawn from maths in its pack's file
or one of the credited picture textures above. No letters, logos, characters or brand names.
- The **Studio sets** (58 brushes in 7 sets, `packs/studio.ts`, pictures in
  `assets/brushes/gen/`) are free and open source like the rest of the app.
- The **brush packs** (1,449 brushes in 39 packs) are Krayumi's own and **not open source**:
  their recipes live in a private repo (`krayumi-brush-packs`, all rights reserved), cloned
  into `tools/brush-pack/library/private/`, and build into `assets/brushes/packs/`;
  both folders are git-ignored. Builds without them simply have no packs.

Regenerate with `node tools/brush-pack/library/build.mjs` (last, after the other scripts); CI
checks that the free files are up to date.

Subscribers get the brush packs from krayumi.com (S17-T02): `node tools/brush-pack/library/publish.mjs`
sends each built pack to the website (`OFFICIAL_PACKS_TOKEN`), which keeps it privately, signs it,
and serves it only to a subscriber's linked app; the app adds it to Brushes while the
subscription is confirmed (`apps/native/src/subscription_brushes.rs`). Public builds never have
them.
