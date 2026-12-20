# Privacy in the Krayumi app

Krayumi is made to work on your computer, offline. It has no accounts you must make, no
adverts, no tracking and no analytics. Your drawings and projects stay on your computer
unless you choose to send something. This page lists every time the app goes online, what
it sends, and where.

Last changed: 16 December 2026.

## What never leaves your computer

- Your projects, drawings, layers, sounds and reference pictures.
- Your settings, brushes, palettes and practice progress.
- Drawing time (the hours you've drawn), crash reports and recovery copies.
- Your file names and folders.

## When the app goes online

### Checking for updates

Every six hours while it's open, the app downloads a small file from GitHub (the
release list on github.com/InfernalSugar/krayumi) to see whether there's a newer beta.
Nothing about you or your work is sent: GitHub sees an ordinary download, with your
internet address, as any website does. You can turn update checks off in
Help › About Krayumi ("Tell me when there's a new version"). A subscriber's app with
"Get new betas early" on (File › Settings… › Account) downloads a second small file the
same way, for betas that go to subscribers first; nothing more is sent.

### Reporting a bug (only when you press Send)

The bug button sends what you typed to krayumi.com, which files it as a public issue on
GitHub. If you leave "Include the app's details" on, it adds the app's version, your
system, your screen size and the workspace and tool you were using. It never sends a
project, a file path, your name or your email. A crash report goes with it only if you
choose to send one after a crash. Reports that can't be sent are kept on your computer
and tried again later. If the app is linked to a krayumi.com account that's subscribed,
the report goes with the link's token so the website can mark it priority; the token only
tells krayumi.com whose report it is, and nothing about your account goes in the public
issue. Without a subscription no token is sent.

### Drawing review with AI (off unless you turn it on)

Only if you turn on Check with AI (File › Settings… › Drawing checks) and give it your
own account. Then a copy of your drawing (at most 1568 pixels on its long side)
and the canvas size go to the service you chose: OpenAI, Anthropic, an OpenAI-style
service at an address you give, or your ChatGPT account through OpenAI's own Codex app.
Nothing else is sent. Your key is kept in a file only you can read, and only ever sent
to that service. That service's own privacy policy applies to what it receives.

### Live collaboration (only in a session you start or join)

The layers you share travel to the other people in the session, directly between the
apps where it can, otherwise through a relay server: iroh's public relays (run by n0,
the makers of iroh), or your own if you set one in Settings. Only people with the
session's code can join. The others see the name you typed and, if you subscribe and leave
"Show my ♥ Supporter badge" on, the badge; nothing else about your account.

### Community brushes and your account (only if you link one)

If you link the app to your krayumi.com account (File › Settings… › Account), the app
keeps a token for it in a file only you can read, and downloads the brush packs you
published or saved there. The website's own privacy policy covers your account.

### Posting to the community (only when you press Post)

File › Post to the community… sends, as your linked account: one picture of the drawing
(at most 2048 pixels on its long side), the title and words you typed, its colours,
which brushes you left ticked, and whether others may download it. It goes to
krayumi.com and is public there under your display name. Never the project file, its
layers or its strokes. You can delete a post on the website.

### Find references (only when you search)

View › Find references… sends what you type to Openverse (api.openverse.org) and
downloads the pictures' thumbnails and, when you add one, the picture, from where they
are kept (Wikimedia Commons, museums, NASA and others). Those sites see an ordinary
download, with your internet address. What you've seen is kept in the app's cache
folder on your computer.

### Voice commands (off unless you turn them on)

Voice commands listen to your microphone and understand what you say with a small speech
model that runs on your computer. What you say is never recorded to a file or sent
anywhere. The first time you turn them on, the app downloads the speech model (32 MB)
from Hugging Face (huggingface.co); it's checked and kept on your computer, and after that
voice commands work offline. Hugging Face sees an ordinary download, with your internet
address. Turn them off in Settings › General.

### Opening links

Links you click (a help page, a picture's source, the website) open in your own web
browser.

## Where the app keeps things

In your own user folders: settings in the config folder, recovery copies, crash reports
and bug reports waiting to be sent in the state folder, and downloads in the cache
folder (on Linux: ~/.config/app.krayumi.native, ~/.local/state/app.krayumi.native and
~/.cache/app.krayumi.native). Deleting them removes them; uninstalling the app doesn't
touch your projects.

## Children

The app collects nothing, so it's safe for any age. Live collaboration and community
brushes are with people you choose; the website's rules cover community brushes.

## Questions

Open an issue at github.com/InfernalSugar/krayumi, or use the bug button in the app.
