# Community-brush storage on Cloudflare R2 (S21-T02)

The site keeps community brushes in two R2 buckets. Without R2 settings it uses folders on
its own disk instead (`data/brush-store`, fine for development). Code:
`apps/web/src/lib/server/brush-store/`. Plan: `docs/planning/COMMUNITY_UPLOADS.md`, ADR-0018.

| Bucket | Public? | Holds |
|---|---|---|
| `krayumi-brush-quarantine` | **No, never** | `uploads/<id>`: uploads waiting for their checks (deleted after 7 days at most) |
| `krayumi-brushes` | Yes, through `brushes.krayumi.com` | `blobs/<ab>/<sha256>.<myb\|png\|json>`: published files, each stored once, never changed |

## One-time setup (Cloudflare dashboard)

1. **R2 → Create bucket** twice: `krayumi-brush-quarantine` and `krayumi-brushes`.
   Location: Automatic. Storage class: Standard.
2. **Quarantine expiry:** `krayumi-brush-quarantine` → Settings → Object lifecycle rules →
   Add rule: prefix `uploads/`, **delete objects 7 days after upload**. (The site deletes them
   too; this catches anything it missed.)
3. **Public address:** `krayumi-brushes` → Settings → Custom Domains → Connect domain →
   `brushes.krayumi.com`. Leave the `r2.dev` address **disabled**.
4. **Caching:** krayumi.com zone → Caching → Cache Rules → Create rule:
   hostname equals `brushes.krayumi.com` → Eligible for cache, Edge TTL: respect origin
   (files are uploaded with `Cache-Control: public, max-age=31536000, immutable`).
   Most downloads then never reach R2, so they cost nothing.
5. **Safe headers:** krayumi.com zone → Rules → Transform Rules → Modify Response Header,
   for hostname `brushes.krayumi.com`: set `X-Content-Type-Options: nosniff` and
   `Content-Security-Policy: default-src 'none'; sandbox`. (Every file already carries a fixed
   content type; settings files carry `Content-Disposition: attachment`.)
6. **API token:** R2 → Manage R2 API Tokens → Create: **Object Read & Write**, applied to
   **only these two buckets**. Copy the Access Key ID and Secret Access Key once.
7. **Billing alert:** Account → Notifications → Add → **Usage Based Billing**, product R2,
   storage, a threshold you're comfortable with (e.g. 10 GB: the end of the free tier).

## The site's settings (`.env` on the server)

```
R2_ACCOUNT_ID=<32-character account id, R2 overview page>
R2_ACCESS_KEY_ID=<from step 6>
R2_SECRET_ACCESS_KEY=<from step 6>
R2_PUBLIC_BUCKET=krayumi-brushes
R2_QUARANTINE_BUCKET=krayumi-brush-quarantine
BRUSH_CDN_URL=https://brushes.krayumi.com
BRUSH_STORE_ALERT_MB=8000      # tell the owner past 8 GB (default)
BRUSH_STORE_MAX_MB=50000       # pause uploads by themselves past 50 GB (default)
BRUSH_NOTIFY_URL=<optional: where the storage alarm is posted>
# BRUSH_UPLOADS_PAUSED=1       # pause uploads from here, whatever the switch says
```

Keep `.env` readable by the site's user only (`chmod 600`).

## The pause switch

```
node apps/web/scripts/brush-uploads.mjs status
node apps/web/scripts/brush-uploads.mjs pause "checking a flood of uploads"
node apps/web/scripts/brush-uploads.mjs resume
```

It works at once, with no restart. Uploads also pause by themselves once storage passes
`BRUSH_STORE_MAX_MB`.

## What it costs

R2 prices as last known (check before launch): $0.015 per GB a month after the first 10 GB,
no download (egress) fees, and per-request fees that caching mostly avoids. If every account
filled its space, 10,000 free accounts (50 MB each) and 1,000 subscribers (1 GB each) would be
about 1.5 TB: roughly $22 a month.
