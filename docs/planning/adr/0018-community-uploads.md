# ADR-0018 — Community brush uploads: converted, checked, limited

**Status:** Accepted (2026-12-09). Plan: [COMMUNITY_UPLOADS.md](../COMMUNITY_UPLOADS.md),
milestone S21. Builds on ADR-0003 (licence-clean, no AI-made content), ADR-0005 (the NSFW
guard) and ADR-0006 (fail closed, reports, deletion cascades).

## Context
Community brushes (S17-T13) let anyone upload brushes to krayumi.com and install them in the
app. Files are stored on Cloudflare R2, paid by the owner. A brush file is a container
(zip for Procreate, a binary format for Photoshop) that can hide large pictures, malware or
illegal images, and a creator's account carries a Donate link worth stealing.

## Decision
- **Nothing foreign is stored.** Uploads are recognised by their bytes, unpacked under strict
  limits, scanned by ClamAV and converted in a sandboxed process by the same Rust importer the
  app uses. Only the Krayumi package that comes out (`.myb` settings, grey PNG pictures
  ≤ 1024 px, a preview drawn by the server) is kept; the original is deleted.
- **Every picture is checked** against known-CSAM hash lists and by the existing NSFW guard.
  A match blocks the upload, suspends the account, preserves evidence in a locked store and is
  reported. Every check fails closed.
- **Limits in packs and MB.** Free: 15 packs of ≤ 50 brushes, 50 MB, 3 packs a day.
  Subscriber: 250 packs of ≤ 100 brushes, 1 GB, 20 packs a day. Extra space is a server
  service, so it fits the subscription rules (SUBSCRIPTION.md); uploading stays free.
- **Creators own their brushes.** Krayumi gets only the right to host them until they're
  deleted; the creator picks the downloaders' licence. Only the creator (or Krayumi for rule
  or legal reasons) removes a brush, and removal takes it out of everyone's synced library.
- **Accounts are protected.** A verified email is needed to upload, report or add a Donate
  link. 2FA is required for creators. Donate-link and password changes need a fresh 2FA code.
- **Published automatically** when every check passes; a new account's first 3 uploads are
  reviewed by the owner first.
- **Delivery is inert.** Fixed content types, `nosniff`, downloads only, never HTML or SVG;
  packages are signed and the app checks the signature before installing.

## Consequences
- Uploads can't ship before accounts with email and 2FA (S17-T01, S21-T15) and the VPS server
  (S16-T01).
- Storage stays cheap even in the worst case (about $22 a month if every account filled its
  space at 10,000 free + 1,000 subscribers).
- Downloaders don't keep a brush its creator removed: this is the owner's choice, unlike shops
  such as Brusher where buyers keep what they bought.
- Legal reporting duties for CSAM depend on the owner's country and must be confirmed before
  launch; this record is not legal advice.
