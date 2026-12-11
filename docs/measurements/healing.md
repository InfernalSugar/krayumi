# Spot healing, patch and content-aware fill: measurements (S19-T04)

Measured with `crates/brush/src/inpaint.rs`'s `measure` test (release build, 16 threads):

```
KRAYUMI_HEAL_OUT=<folder> cargo test --release -p krayumi-brush inpaint::measure -- --ignored --nocapture
```

Error is the mean absolute difference from the clean picture over the mended pixels, in
0–255 colour levels (lower is better; under about 5 is hard to see).

| Case | Error before | Error after | Time |
|---|---|---|---|
| Scanned drawing (paper grain, graphite circle, hatching): three dust specks (one on the hatching) and a stray line, each spot-healed with one stroke | 76.5 | **3.3** | 32 ms for all four |
| Patch: a 32 px blot on a gradient sky, dragged 100 px down onto clean sky | — | **1.7** | 1 ms |
| Content-aware fill: a 60 px hole in an area of hatching | — | **7.8** | 21 ms |
| Content-aware fill, hard: the same hole swallowing most of a small hatched half-circle | — | 23.7 | — |
| A 120 px hole in a 2400 × 1800 page | — | — | 105 ms |

Pictures (in `healing/`):

- `heal-scan-dirty.png` → `heal-scan-healed.png`: the specks and the stray line are gone, and
  the hatching runs through where the speck on it was.
- `heal-sky-blot.png` → `heal-sky-patched.png`: no seam. A plain copy from 100 px lower would
  be visibly the wrong shade of the gradient (the Poisson blend fixes that).
- `heal-fill-selection.png`: the hatched area filled across a 60 px hole.
- `heal-fill-hard.png`: the limit. With only a thin crescent of hatching left around the hole,
  the fill takes the plain paper texture around it instead. The same happens to a few
  widely spaced, hand-drawn lines crossing a large selection: the line ends grow in a little
  way from each side and stop. Patch is the tool for those, since you choose where the
  mend comes from. The Help entry for Content-aware fill says so.

## Method

- **Fill** (spot heal, content-aware fill): coarse-to-fine completion after Wexler, Shechtman
  and Irani, using Barnes et al.'s PatchMatch for the nearest-patch search. Details:
  - 7 × 7 patches in premultiplied colour, so see-through areas fill see-through.
  - Each scale is shrunk with a [1 3 3 1] low-pass first, so fine hatching becomes its tone
    rather than a moiré.
  - The first coarse pass matches on known pixels only.
  - Each finer scale is first rebuilt from the coarser scale's matches.
  - Only a window of twice the hole's size around it is searched.
  - Seeded and banded, so it gives the same result every time and on any number of
    threads.
- **Patch**: the copy plus a harmonic correction field (Pérez, Gangnet and Blake's Poisson
  editing), solved by over-relaxation, equal to (here − copy) on the region's edge.
