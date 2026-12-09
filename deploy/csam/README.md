# Child sexual abuse material (CSAM): protection and what to do on a match (S21-T06)

> **Not legal advice.** Reporting and preservation duties depend on where Krayumi operates
> and where its users are. Before community uploads open, confirm them with a lawyer for
> your country (and for the US, where NCMEC and many users are). Nothing here replaces that.

## What the site does

Code: `apps/web/src/lib/server/csam.ts`, the upload endpoint, `crates/brush-convert/src/scan.rs`.

1. **Known-abuse hash matching, first.** Every upload's MD5 / SHA-1 / SHA-256, and those of
   every file inside it when it's a zip (hashed inside the locked-down converter), are
   matched against the list in `CSAM_HASH_LIST`. This happens before any other check, so even
   an upload the later checks would refuse is matched. **Without a readable list, uploads
   are refused.**
2. **On a match:** the upload is blocked, and the account is closed for good: no uploads,
   every session ended, sign-in refused. The upload is preserved untouched in the **locked
   evidence store** (`R2_EVIDENCE_BUCKET`, default `krayumi-evidence`: private, never swept,
   never served). A case is recorded, and you're told at once through `BRUSH_NOTIFY_URL`
   with the case id only. The uploader sees only "This account has been closed."
3. **The NSFW guard** (the ref-service's open_nsfw model) looks at every picture: each one
   the upload carries, decoded inside the converter, thumbnails included, and each picture
   of the pack. A hit holds the upload for a person to review (no strike; on Krayumi's own
   1,808 brush pictures it wrongly flagged 2). No answer from the guard refuses the upload.
4. **Cloudflare's CSAM Scanning Tool** (below) watches everything served from the public
   brush domain, as a last net.

Nobody is ever shown the material. Reviewers of held uploads only see blurred previews
(S21-T09).

## Before uploads open

- **A hash list.** Apply for NCMEC's hash-sharing programme (for electronic service
  providers) and/or an industry programme. Put the hashes in a file, one a line (MD5, SHA-1
  or SHA-256 hex; `#` comments allowed), readable by the site only, and set
  `CSAM_HASH_LIST=/path/to/list`. The site reloads it when the file changes.
- **Cloudflare CSAM Scanning Tool:** Cloudflare dashboard → the krayumi.com zone → Caching →
  Configuration → CSAM Scanning Tool. Turn it on with an email address that is read every
  day. It checks cached content served through Cloudflare (the public brush domain).
- **Perceptual matching (recommended).** Hash lists only catch identical files. Apply for
  Microsoft **PhotoDNA** (free for qualifying organisations) or Thorn **Safer**. Once
  approved, implement `PictureMatcher` (`csam.ts`) with their API and run it on the
  converter's decoded pictures (`pack.scan.pictures`). Their APIs are only documented to
  approved members, so it isn't written yet.
- **Reporting route.** Register with the NCMEC CyberTipline as a reporting service
  (CyberTipline reports are accepted from outside the US). Find out the route to the local
  authorities in your own country.
- **Evidence bucket.** Create `krayumi-evidence` in R2, private, with **no** lifecycle rule,
  and an API token that only the site uses.

## When the alert comes

1. **Don't open or download the evidence.** Viewing or copying it can itself be a crime.
2. `node apps/web/scripts/csam-cases.mjs show <case id>` prints what a report needs: when,
   the account and its email, the address it came from, the file's name, size and matching
   hash.
3. Report it to the NCMEC CyberTipline (and to your local authorities, as your lawyer
   advises), giving those details. When they ask for the file, give it to them as they
   instruct, from the evidence store, without viewing it.
4. `node apps/web/scripts/csam-cases.mjs reported <case id> <their reference>`.
5. Keep the evidence and the case as long as the law requires (in the US, providers must
   preserve a report's contents for one year). Delete it only when your lawyer says you may.

`node apps/web/scripts/csam-cases.mjs list` shows every case, unreported ones first.

## Tests

Tests never use real material. The e2e site's hash list holds the SHA-256 of a harmless
marker text ("KRAYUMI SAFETY PIPELINE TEST FILE - NOT ABUSE MATERIAL"). Uploading it, on its
own or inside an archive the intake gate would refuse, must run the whole path: blocked,
account closed and signed out for good, evidence kept byte for byte, case recorded, owner
told (`apps/web/e2e/brush-store.e2e.ts`, `src/lib/server/csam.test.ts`).
