# PencilPilot → Krayumi (2026-11-30)

The app, the site, the repository (`InfernalSugar/krayumi`) and every package, crate, setting
and file were renamed from PencilPilot to Krayumi, and the site's address is now
`krayumi.com`. `tools/rebrand/rename.sh` is that rename as one step: run it at the root of a
branch made before the rename, then merge `dev`.

## Kept on purpose

These names never show, and changing them would lose people's work or break what's already
shared, so they keep the old name:

| What | Where | Why |
|---|---|---|
| The eight built-in brushes' ids, `pencilpilot-rough-pencil` … `pencilpilot-hair-strands` (and their files) | `apps/web/static/brushes/`, the brush packs | Saved in projects, favourites and My brushes: a new id would leave those pointing at nothing |
| Drawing together's strings: `pencilpilot/share/1`, `pencilpilot-share project id`, `pencilpilot-share join v2`, `pencilpilot-share edit v1` | `crates/share` | A shared project's id and every invite are made from them: new ones would orphan shared projects and stop older apps joining |
| The website's saved-history database, `pencilpilot` | `apps/web/src/lib/history.ts` | People's past drawings in their browser |
| `.ppstudio` project files, `pp.*` settings keys, the `ppstudio` crate | everywhere | Never had the old name in them |

## Carried over the first time the new app starts

- **The app (Tauri):** its folders `app.pencilpilot.studio` (data, config, cache; on Windows
  `%APPDATA%` and `%LOCALAPPDATA%`) are moved to `app.krayumi.studio`, with the projects'
  recovery copies, drawing together's key and the window's own storage
  (`apps/studio/src-tauri/src/old_name.rs`).
- **The native app:** `app.pencilpilot.native`'s settings and state folders move to
  `app.krayumi.native`; drawing together's key is still found in the current app's old
  folder until that one has moved (`apps/native/src/paths.rs`).
- **Settings in the environment:** every `PENCILPILOT_*` still works, read as `KRAYUMI_*`
  when that isn't set (both apps).
- **The site's database:** `data/pencilpilot.db` (with `-wal`, `-shm`) becomes
  `data/krayumi.db` when there's no new one (`apps/web/src/lib/server/db.ts`).

Nothing is ever moved over a folder or file that already has the new name. If a move is cut
short (on Windows a file can be in use), what's left comes over on a later start.

Recorded results (`tools/baseline/results/`, `tools/native-qa/evidence/`) keep the old name:
they record what was measured then.

## What changes for people

- Installed apps from before the rename looked for updates at `pencilpilot.app`, which was
  never ours: they won't be offered this one, so Krayumi is installed fresh (Linux AppImage
  or .deb, Windows installer). On Windows the old "PencilPilot" entry stays in Apps until it's
  uninstalled; its files are already moved, so if it's opened again it starts empty, with a
  new drawing-together key (others see it as a different person). Uninstall it instead.
- Desktop entries, the Linux package (`krayumi-beta`) and the binaries are new names.
