# Press profiles

CMYK output profiles the app uses for print exports and the print preview
(`src/print.rs`). They come from colord 1.4.8 (`/usr/share/color/icc/colord/`), made by
its `cd-create-profile` from the published characterisation data. Each profile's metadata
says `License: CC0`, and its copyright tag reads "This profile is free of known copyright
restrictions".

| File | Press |
|---|---|
| `FOGRA39L_coated.icc` | FOGRA39: coated paper, offset, Europe (ISO 12647-2) |
| `GRACoL_TR006_coated.icc` | GRACoL 2006 (CGATS TR 006): coated paper, US |
| `SWOP_TR003_coated_3.icc` | SWOP 2006 (CGATS TR 003): web-coated (magazine) paper, US |
