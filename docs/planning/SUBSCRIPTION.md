# The subscription (S17)

Decided by the owner on 2026-12-06.

## The rules
- **The app is free and open-source, all of it, always.** Every tool, every feature,
  opening and saving files, drawing together peer to peer, the maths checks, AI with your
  own key, the sketchbook, the 312 free brushes. Nothing in the app is locked.
- **There's no one-time purchase.** There's one subscription, and it pays for content and
  services: things that live on Krayumi's servers or cost money to make.
- **Community brushes are free.** People make and share their own brushes on the website.
  Each has a **Donate** button that sends money straight to its creator's PayPal. Krayumi
  takes nothing, because handling that money would need a trade licence the owner doesn't
  have.
- **Reference photos stay free.** They come from Pixabay at no cost, so they're never part
  of the subscription.
- A subscription is a sale: it runs only under the owner's own licence, through a payment
  provider that handles taxes. Chosen on 2026-12-17: **Polar** (polar.sh, merchant of record,
  for tax compliance everywhere), **$4.99 a month** or **$49.99 a year**. Setup: the website
  repo's `deploy/polar/README.md`.

## What the subscription gives (one issue each)
| Task | What |
|---|---|
| S17-T01 | Accounts and payments: sign-in shared with the website, the subscription, and the app knowing who's subscribed (the app works fully without an account) |
| S17-T02 | Every brush, and every future brush pack |
| S17-T03 | Cloud saves: projects synced between devices, online version history, your brushes, palettes, settings and workspaces on every computer |
| S17-T04 | Every content pack: palettes, gamut masks, paper textures, screentones, image-hose packs, mannequin poses, templates, fonts, starter projects |
| S17-T05 | ~~AI critique included~~ Not part of the subscription (decided 2026-12-23): Check drawing with AI uses the person's own ChatGPT, Claude or other API key, free for everyone |
| S17-T06 | Hosted drawing together: rooms on Krayumi's server that keep a shared project online (5 an account, 12 people at once, counted in the 20 GB of cloud space), sessions recorded for 30 days. Anyone comes in with the room's code; peer to peer stays free |
| S17-T07 | Share links: a drawing, animation or timelapse published to a krayumi.com page with a player |
| S17-T08 | A portfolio page on krayumi.com, and a chance to be featured in the community gallery |
| S17-T09 | A say in what's built: Suggest a feature and voting (subscribers; anyone can read the board), betas 7 days before everyone else |
| S17-T10 | Monthly challenges with feedback: a theme, subscribers' entries checked by the maths checks (and by AI with their own key), cheers make a shortlist and the owner picks the featured ones |
| S17-T11 | Priority support: subscribers' bug reports first |
| S17-T12 | A supporter badge and cosmetics in play-together (S16) |
| S17-T13 | Community brushes on the website: made, shared and downloaded free, each with a Donate button to its creator's PayPal (not part of the subscription; Krayumi takes nothing). Uploads, checks and limits: [S21](COMMUNITY_UPLOADS.md) |
| (S21-T08) | More upload space for community brushes: 250 packs of up to 100 brushes and 1 GB, instead of 15 packs of up to 50 and 50 MB (uploading and downloading stay free) |

## Order
T01 first: nothing paid works without accounts and payments (it shares its sign-in and
server with S16-T01). Then the content (T02, T04) and cloud saves (T03), the core of the
plan. The rest as the server grows.
