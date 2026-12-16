# ✏️ Krayumi

**Learn to draw by matching references, and get a score and real tips from plain measurements.**

Pick a reference (Anime, Real life, Animals, Environment, Cartoon…), draw it on a
fixed-size canvas, and submit. Krayumi measures your drawing against the
reference (proportions, angles, shapes, light and dark, line confidence), gives you a
score out of 10, and tells you the 2–3 most useful things to fix, with lessons and
drills to practise them.

> 🚧 Early development. See the [plan and milestones](docs/planning/README.md).

**The app:** [getting started](docs/app/GETTING_STARTED.md) · [keyboard map](docs/app/KEYBOARD.md) · [the project file format](crates/ppstudio/FORMAT.md)

## How it works

- **Website:** krayumi.com is built from a separate private repo (Krayumi-Web), which uses this repo's shared packages, WebAssembly crates and `content/`
- **Grader:** Rust compiled to WebAssembly (`crates/grader`, `crates/grader-wasm`). It runs in your browser, so grading is instant and free.
- **Feedback:** a Rust rules engine (`crates/feedback`) turns measurements into tips written by people (`content/`)
- **Measured, not guessed.** Scores and tips come from measurements and hand-written rules ([ADR-0002](docs/planning/adr/0002-maths-grading.md)).

## Develop

Requirements: Rust (with the `wasm32-unknown-unknown` target), [wasm-pack](https://rustwasm.github.io/wasm-pack/), Node 22+, pnpm 10.

```sh
pnpm install
pnpm wasm         # builds the WASM grader and brush engine
cargo test        # Rust tests
pnpm test         # shared packages' unit tests
```

## Configuration

One git-ignored `.env` at the repo root:

| Variable | What for |
|---|---|
| `PIXABAY_API_KEY` | reference importer + Endless reference service |

## Licences

- Code: [MIT](LICENSE)
- Teaching content in `content/`: [CC BY-SA 4.0](content/README.md)
- Reference images: each keeps its own licence and is credited on the site. See [LICENSING.md](docs/planning/LICENSING.md).
