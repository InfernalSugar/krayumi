# The brush converter on the server (S21-T04)

Every community-brush upload is read by `krayumi-brush-convert` (`crates/brush-convert`),
never by the website itself. The converter runs as its own process for each upload and
locks itself down before it reads the file:

- **seccomp:** only reading its input, writing its answer and managing memory are allowed.
  Opening a file, writing one, any network use, starting a program or a thread kills it at
  once (`tests/sandbox.rs` checks each).
- **Limits:** 1 GiB of memory, 20 s of CPU, no files written, no core dumps, `no_new_privs`.
- The website starts it with **no environment** (no secrets), in `/`, kills it after 30 s,
  runs at most 2 at a time, and keeps only the new files it writes out: `pack.json`, `.myb`
  settings (version and settings only), grey PNG pictures ≤ 1024 px. The upload itself is
  never published.

It runs only on Linux. Elsewhere it refuses to start, so it never runs unprotected.

## Install

```
cargo build --release -p krayumi-brush-convert
sudo install -m 755 target/release/krayumi-brush-convert /usr/local/bin/
```

It draws each published brush's sample stroke for its pack page (`--previews`, #757) with
the app's own brush engine (`crates/brush-look`). A brush made from a library brush is drawn
from the library compiled into it (`apps/web/static/brushes`, and the private brush packs'
`packs/` when they're there at build time): build it on a checkout that has them, and build
it again when the library changes. A brush whose library brush it doesn't have just gets no
stroke (its page shows its tip picture).

and in the site's `.env`:

```
BRUSH_CONVERT_BIN=/usr/local/bin/krayumi-brush-convert
```

Without it, uploads are refused ("Brush files can’t be read right now"): the site fails
closed.

## Fuzzing

`cargo test -p krayumi-brush-convert` damages good files of every format thousands of ways
(`KRAYUMI_FUZZ_ROUNDS=50000` for a long run). For a deep run on nightly Rust:

```
cd crates/brush-convert
cargo +nightly fuzz run convert -- -max_total_time=600
```
