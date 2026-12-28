# ADR-0002 — Grading and critique from maths and rules only

**Status:** Accepted (2026-11-18); amended by ADR-0016 (2026-12-06): Check my drawing may also use an AI critique, off by default, with the person's own account. Reference grading stays maths-only.

## Decision
Scores and feedback are produced **only** by maths measurements and hand-written rules. No generative or vision-language models, and no learned scoring models. Optional learned pose detection is also out of scope unless this ADR is revisited.

## How grading works
Each method gives a 0–1 similarity, and they are blended with per-category weights into a 1–10 score:

| Method | Measures |
|---|---|
| Keypoint matching (Procrustes) | proportions, angles, placement |
| Outline matching (chamfer distance) | shape accuracy, tolerant of small wobbles |
| Silhouette overlap (IoU) | big shape |
| Grid comparison | *where* the errors are |
| Light/dark (blurred tone map) | shading and values |
| SSIM | general structural likeness |
| Line-direction correlation (structure tensor) | relevance: does the drawing depict the reference at all? Low relevance caps the score near 1 |
| Stroke quality | line confidence (smoothness, retraces, speed) |

Drawings are auto-aligned before comparison, a passing threshold keeps tiny errors near 10, and weights are tuned against human-labelled samples (M8).

## How feedback works
Measurement → diagnosis rule (TOML) → tip (templated with real numbers) → lesson + drill. Show the top 2–3 problems plus one strength, draw them on the drawing, and track recurring mistakes over time.

## Drills (2026-12-28)
A drill has an exact answer, so its score is no longer the blended one above: it's how many pixels off the drawing is, through one curve for every drill (`crates/drills/src/precise.rs`; what each kind counts: `score.rs`). The blended grade still picks the tips, and scores real pictures. `crates/drills/tests/fair.rs` draws every drill with its own brush, as well or as badly as is known, and holds the scores to it; `examples/score_audit.rs` prints them all. Results say which scale they're on (`DrillResult::scale`), and the two aren't compared.

## Why
Free to run, consistent and explainable scores, and every piece of advice is written and checked by people.
