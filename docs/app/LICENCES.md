# Licence review

What Krayumi is built from, under which licences, and what keeps it that way. Reviewed
12 December 2026 for the v1.0 beta (S11-T05, #215).

## Krayumi's own

- **Code:** MIT ([LICENSE](../../LICENSE)).
- **Teaching content** in `content/`: CC BY-SA 4.0.
- **Brushes:** a port of the MyPaint brush engine; the bundled brushes are CC0 packs
  (MyPaint, Aotz, Dirty, Concept Design) and Krayumi's own. Each is credited in
  Help › About Krayumi.
- **Fonts:** Bricolage Grotesque and Inter, SIL Open Font License 1.1.

## The native app's Rust crates

Every crate built into the app is listed, with its licence's text, in
[`apps/native/licences/third-party.txt`](../../apps/native/licences/third-party.txt),
which the app shows in Help › About Krayumi › Licences. 472 crates (a crate offered
under several licences is counted under the one used):

| Licence | Crates | Notes |
|---|---|---|
| MIT | 405 | permissive |
| Unicode-3.0 | 18 | permissive (the ICU and Unicode data crates) |
| Apache-2.0 | 15 | permissive, keeps notices |
| BSD-3-Clause, BSD-2-Clause, ISC, Zlib | 17 | permissive |
| MPL-2.0 | 16, all Symphonia (audio decoding) | file-level copyleft: we don't change its files, so nothing of ours is affected; its source is public |
| CDLA-Permissive-2.0 | 1, webpki-roots (certificate list) | permissive data licence |
| TOST-1.0 | OpenUSD schema definitions inside the openusd crate | Apache-2.0 with a trademark clause; its text is included |

**Kept this way by:** `tools/licences/about.toml` lists the only licences allowed;
`tools/licences/notices.sh` (cargo-about) refuses any crate under another and writes the
notices file; the test `the_notices_name_every_crate_built_in` fails CI when a crate is
built in but missing from the notices, so a new dependency can't land without passing
the list.

## Programs carried with the app, and ones it uses

- **Rhubarb Lip Sync** (MIT), shipped beside the app for lip-sync, with its licences.
- **FFmpeg** (LGPL-3.0, BtbN's LGPL build 9.0.2, no GPL parts), shipped beside the app as
  a separate program, `krayumi-ffmpeg` (Windows installer and portable zip, Linux
  AppImage), never linked into it, with its licence text beside it
  (`krayumi-ffmpeg-LICENSE.txt`) and its source offer in the notices; fetched and checked
  by `apps/native/packaging/fetch-ffmpeg.sh`. MP4 goes through x264 when an FFmpeg
  installed on the computer has it (it's used first), else through Windows' own H.264
  encoder (Media Foundation); the shipped build has no x264, and no OpenH264 is used for
  H.264 (its patent licence only covers Cisco's own binaries). So on Linux without an
  installed FFmpeg, videos are WebM, ProRes or GIF. The `.deb` recommends the system's
  `ffmpeg` instead of carrying one.
- **Codex** (the optional AI critique) is OpenAI's own app, installed by the person.

## The website's packages

74 production packages (the rest are build and test tools, not shipped): 57 MIT, 7 ISC,
4 MIT OR Apache-2.0, 1 Apache-2.0, 1 BSD-3-Clause, 1 MIT-0, 1 0BSD, and the two fonts
(OFL-1.1). **Kept this way by** the website repo's licence check (Krayumi-Web `tools/licences/web-check.mjs`), run in CI on every pull
request: a package under a licence not on the list fails the build.

## Pictures and other content

- **Reference pictures** keep their own licences: CC0, Public Domain Mark and CC BY from
  trusted collections, and the Pixabay Content License on the website (ADR-0003). Their
  credits go with them (in the app, under the picture).
- **Community brushes** are their creators', under the licence each creator picks when
  uploading (S21-T01).

## Not allowed

GPL, AGPL, LGPL (built in), SSPL, any "non-commercial" or "no derivatives" licence, and
code or assets with no licence. A dependency that needs one of these is replaced, or kept
outside the app as a separate program (as with FFmpeg, shipped beside it unlinked).
