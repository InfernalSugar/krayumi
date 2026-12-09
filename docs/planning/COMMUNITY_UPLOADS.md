# Safe community brushes (S21)

Decided by the owner on 2026-12-09. Decision record: [ADR-0018](adr/0018-community-uploads.md).
This milestone is how community brushes (S17-T13, #567) get uploaded, checked, stored and
removed safely. It needs accounts (S17-T01) and Krayumi's server (S16-T01) first.

## Why
Anyone will be able to upload brushes, and they're stored on Cloudflare R2, which the owner
pays for. Normal brushes are tiny: on 2026-12-09 all 1,811 of Krayumi's own brushes took
16.6 MB, about 9 KB a brush. The real risks are not ordinary brushes but:
- huge or abusive files (people using the storage as free file hosting);
- malware hidden in a brush file;
- illegal pictures, CSAM above all, hidden in brush tips and grains;
- stolen brushes (paid packs re-uploaded) and AI-made brushes (ADR-0003);
- stolen creator accounts (someone swapping the Donate link for their own PayPal).

## The rules
- **Creators own their brushes, 100%.** Krayumi owns none of them. Uploading gives Krayumi
  only a non-exclusive right to store and serve the brush, which ends when the creator
  deletes it.
- **The creator picks the licence** downloaders get: personal only, personal + commercial,
  or CC0. Sharing the files again is not allowed unless the creator chose CC0.
- **Only the creator removes a brush.** Krayumi also takes brushes down for breaking the
  rules or for legal reasons. A removed brush leaves everyone's library.
- **Your brushes follow your account.** The brushes you published and the community brushes
  you favourited are synced to every device you sign in on, free for everyone.
- **Published automatically, except for new accounts.** A brush that passes every check goes
  live at once. A new account's first 3 uploads wait for the owner's approval.
- **Every brush format the app imports is accepted**, and none of them is ever stored: the
  server converts each upload into Krayumi's own format and throws the original away.
- **Fail closed.** If any check can't run (scanner down, model missing, timeout), the upload
  is refused (as in ADR-0006).

## Limits
Limits are counted in **packs** and **MB**, not single brushes.
- **Brush:** one brush in the picker.
- **Pack:** one uploaded file (a `.brushset`, an `.abr`…) becomes one pack on the website.
- **Upload:** sending one pack. "3 a day" means 3 packs a day.

| | Free | Subscriber |
|---|---|---|
| Packs published | 15 | 250 |
| Brushes per pack | 50 | 100 |
| Total space | 50 MB | 1 GB |
| New packs a day | 3 | 20 |
| Biggest upload file | 20 MB | 50 MB |
| One brush | settings ≤ 64 KB, each picture ≤ 1 MB after conversion | same |

If a subscription ends, nothing is deleted: the person can't upload again until they're back
under the free limits.

**What fits.** Krayumi's own 1,449 library brushes are 39 packs of 29–52 brushes (median 35),
7.4 MB in all: about 5 KB a brush, because most are drawn from maths. Brushes brought in from
Procreate or Photoshop carry real pictures. After conversion (grey, ≤ 1024 px) they're an
estimated 50–300 KB a brush.

| | Free | Subscriber |
|---|---|---|
| Small brushes like Krayumi's (~5 KB) | 15 packs × 50 = 750 brushes, ~4 MB | 25,000 brushes |
| Picture-heavy imports (~150 KB, an estimate) | ~330 brushes, about 9 packs of 35 | ~6,600 brushes |

**What it can cost.** If every account filled its space: 10,000 free accounts × 50 MB = 500 GB,
about $7 a month; 1,000 subscribers × 1 GB = 1 TB, about $15 a month. Prices are R2's as last
known ($0.015 per GB a month, first 10 GB free, no download fees); check them before launch.

**The knobs:** the pack count stops spam, the MB is the real cost, packs a day stops floods,
brushes per pack keeps packs tidy (Brusher's packs average about 42).

## What happens to an upload
```
sign in (verified email, 2FA for creators)
  → quota and rate check                     (T08)
  → intake gate: real file type, size, zip rules   (T03)
  → private quarantine bucket                (T02)
  → ClamAV scan, fail closed                 (T05)
  → convert in a sandbox → Krayumi package   (T04)   original deleted
  → picture checks: CSAM hash match + NSFW guard   (T06)
  → name, description, Donate link checks    (T07)
  → new account's first 3? → owner review queue    (T09)
  → signed package in the public bucket      (T02, T12)
```

## Tasks (one issue each)
| Task | What |
|---|---|
| S21-T01 (#724) | Rules and creator rights: upload policy and terms, the creator's licence choice, banned content, copyright/takedown contact, strike → suspend → ban |
| S21-T02 (#725) | Storage layout and cost guard: quarantine and public buckets, files named by content hash, cached downloads, usage per account, "pause uploads" switch, billing alert |
| S21-T03 (#726) | Allowed file types: checked by real bytes; every format the app imports (`.myb`, `.krayumibrushes`, `.abr`, `.brush`/`.brushset`, `.bundle`/`.kpp`, `.gbr`/`.vbr`, PNG/JPEG/WebP tips); nothing hidden after a file; zip-bomb and path rules |
| S21-T04 (#727) | Convert in a sandbox: the app's importer is now a shared crate (`crates/brush-import`); `crates/brush-convert` locks itself down (seccomp, 1 GiB, 20 s) and writes a Krayumi pack; the original is never published; fuzzed (`deploy/brush-convert`) |
| S21-T05 (#728) | Malware scanning: ClamAV (clamd INSTREAM) before conversion, failing closed (no scanner, down, slow, stale signatures); a flagged upload earns a severe strike; the converter's output checked again (`pack-check.ts`); setup in `deploy/clamav` |
| S21-T06 (#729) | CSAM protection: known-abuse hash lists (the upload and every file inside, before any other check; no list = no uploads); a match closes the account, preserves the upload in a locked store, records a case and alerts the owner; the NSFW guard on every picture holds hits for review; Cloudflare's scanning tool on the public domain; PhotoDNA/Safer once approved (`deploy/csam`) |
| S21-T07 (#730) | Text and link checks (`lib/community/text-check.ts`): no links in names, descriptions or tags; no sexual, hateful, child-exploitation or AI-made words, disguises undone; spam and length rules; brush names inside uploads and display names checked; Donate links PayPal only, rebuilt from their parts (account page) |
| S21-T08 (#731) | Quotas and rate limits (`lib/server/brush-quota.ts`): packs, new packs in the last 24 hours, space and brushes per pack, each refused with what's used and left; uploads waiting for checks count; a file with too many brushes is refused, not cut short; the account page shows it all |
| S21-T09 (#732) | Publishing, review queue, reports (`lib/server/brush-publish.ts`): upload page (file → checks → details), /brushes and pack pages with licence and Donate button; a new account's first 3 packs and safety-flagged uploads wait for the owner at /admin/brushes (blurred previews made in the converter); 3 reports hide a pack, a child-abuse report hides it at once; restore or take down with a strike; takedown requests listed |
| S21-T10 (#733) | Brushes follow the account (`lib/server/brush-library.ts`): favourites, /brushes/library, the library feed for the app; the desktop app links with a code approved on the website and gets its own token (unlink on the account page). The app's install and offline copy come with T12's signatures |
| S21-T11 (#734) | Creator removal (`lib/server/brush-removal.ts`): "Remove this pack" on its page (creator only, confirmed); gone from the website, every favourite and storage at once; fans' libraries list it as removed by its creator (or by Krayumi for takedowns) so the app drops it; deleting an account removes its packs first |
| S21-T12 (#735) | Safe delivery to the app: each pack signed (Ed25519, `lib/server/pack-sign.ts`) over its files' SHA-256s; the app (`apps/native/src/community.rs`, Settings › Account) links by code, then checks the signature and every file before installing packs as brush sets, drops removed ones saying who removed them; brush files served with `CSP: sandbox` |
| S21-T13 (#736) | Abuse monitoring and audit log (`lib/server/brush-watch.ts`): every upload try counted; a site or account spike (BRUSH_ALARM_*_PER_HOUR) tells the owner at once, once an hour; a moderation log of every action (owner's, automatic, creators' removals, pauses, alarms); both on /admin/brushes |
| S21-T14 (#737) | Test corpus and checks in CI (`apps/web/src/lib/server/bad-files`): 35 bad files made in code (disguised programs, polyglots, zip bombs and tricks, broken .abr, a 60 000 px claim, EICAR, the harmless known-abuse marker) run through every check in the upload's order, each stopped no later than its check, and 3 good files let through; the converter's damaged-copies run and cargo-fuzz target cover the parsers |
| S21-T15 (#738) | Account security: email verification (a 24-hour link; Google-made accounts verified; needed to upload, report or add a Donate link); two-step sign-in (authenticator app, QR, 10 recovery codes, each code once; asked after password or Google; required to share brushes; Donate-link and password changes need a fresh code and email the owner); accounts made with someone else's email lose what their maker set up when Google links them; email via SMTP_URL (`lib/server/mailer.ts`). Passkeys and changing an email address: #766 (passkeys answer the sign-in step beside the app, need two-step on and a fresh code to add, removed when it's turned off; a new email changes only when the link sent to it is opened, the old address is told) |
| #757 | Stroke previews: the app's brush look (texture settings, tweaks, the picker's stroke picture) moved into a shared crate (`crates/brush-look`); the converter draws each brush's stroke at publish (`--previews`, engine threads started before the lock-down) from the pack alone, as the app installs it (an app test checks the pictures match pixel for pixel); stored beside the pack (`brush_pack_previews`, not in its files, signature or the creator's bytes) and shown on its page, the tip picture otherwise |

## Order
T15 (with S17-T01) → T01 → T02 → T03 → T04 → T05 and T06 → T07 → T08 → T09 → T12 → T10 and
T11 → T13, with T14 alongside from T03 on. **Nothing goes live until T15, T01–T09 and T12
are done.**

## Compared with Brusher
Brusher (brusher.art, terms of July 2026) is a shop, not a community: its own team sells its
packs (169 packs, 7,150+ brushes) and outside creators can't upload, so there are no upload
limits to compare. Its terms compare like this:

| | Brusher | Krayumi community |
|---|---|---|
| Who owns the brushes | Brusher | The creator, 100% |
| What users get | A paid, non-exclusive, perpetual licence, personal + commercial | A free download under the licence the creator picked |
| Sharing the files again | Banned | Banned unless the creator chose CC0 |
| Keep forever | Yes, re-download any time | No: a brush its creator removes leaves everyone's library |
| Accounts, 2FA, email checks | Not mentioned | Verified email for everyone, 2FA for creators |
| Takedowns | Not stated | Reports, review, copyright contact |
| Money | Sales, final once delivered | None: Donate goes straight to the creator |

Because Brusher (like every paid shop) bans sharing its files, a Brusher pack uploaded here
is stolen content: T01's copyright contact and T09's takedowns handle it.
