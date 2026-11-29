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
| Brush pack (196 `.myb` brushes + preview images in `apps/web/static/brushes/`) | [mypaint-brushes](https://github.com/mypaint/mypaint-brushes) v2.0.2 | CC0-1.0 (per the pack's `Licenses.dep5`). Artists: the MyPaint team, David Revoy, Brien Dieterle, Guillaume Loussarévian, Ramón Miranda, Marcelo “Tanda” Cerviño |

The pack's build scripts are GPL-2+ and are **not** vendored. Regenerate the brush folder with
`node tools/brush-pack/build.mjs <extracted mypaint-brushes v2.0.2>`.

**Studio sets** (`studio-*` brushes, `packages/paint/src/studio-sets.ts`): PencilPilot's own
brushes in the styles of popular iPad brush packs (watercolour washes, gouache, dry media,
lettering, shaders, stamps). They are **remade from scratch, not copied**: each is a CC0 brush
from the pack above with new settings, using textures already in the app (credited above and in
About) or pictures drawn from maths in `stamp-shapes.ts` and `halftones.ts`. No brush file,
shape or grain picture from Procreate, Brusher or any paid brush shop is used. A person's own
`.brush`/`.brushset` files can still be imported for their own use (kept in their browser, never
shipped).

**Brush library** (`tools/brush-pack/library`, 1,499 brushes in 45 packs including the Studio
sets; the brushes the app will sell in packs): the same rules. Every brush is a CC0 MyPaint
brush with new settings. Every picture it uses (895 tips, stamps and grains in
`apps/web/static/brushes/gen/`) is either drawn from maths in its pack's file or one of the
credited picture textures above. No letters, logos, characters or brand names. Regenerate with
`node tools/brush-pack/library/build.mjs` (last, after the other scripts); CI checks that the
files are up to date.
