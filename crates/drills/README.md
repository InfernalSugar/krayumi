# krayumi-drills

The fundamentals drills for both apps (#626): the list (`drills.json`), each drill's seeded
target as SVG, the line maths and a round's score. The website's generators
(`apps/web/src/lib/drill*`) came first; this crate draws exactly the same SVG for the same
seed and size, so a drill plays and scores the same in the native app.

Both sides are tested against `tests/fixtures`, written by the website's generators:

- `apps/web/src/lib/drills.parity.test.ts` fails when a website generator or the drill list
  changes and the fixtures don't;
- `cargo test -p krayumi-drills` fails when the Rust targets don't match the fixtures.

After changing a drill on the website, write the fixtures again (from `apps/web`):

```sh
DUMP_DIR=$PWD/../../crates/drills/tests/fixtures npx vitest run --project server src/lib/drills.dump.test.ts
```

then port the change here until `cargo test -p krayumi-drills` passes.

Feature `render` (the native app) draws a target's SVG into pixels with resvg.
