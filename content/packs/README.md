# Free content packs

The packs that ship with the app, free for everyone and open source (CC0): one folder per
pack, named after its id, with its `pack.json`. The format is in
[`crates/packs/FORMAT.md`](../../crates/packs/FORMAT.md).

Only `free` packs belong here; the app refuses a `subscription` pack in this folder.
Subscription packs are made in the private packs repo and reach subscribers as downloads.

The installers carry this folder beside the app (`lib/krayumi/packs`).
