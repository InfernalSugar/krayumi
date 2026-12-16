# Test files

- `csp-pencil.sut`, `csp-group.sutg`: made for these tests (with Python's sqlite3) the way
  Clip Studio lays a brush out: `Node`, `Variant` and `MaterialFile` tables, the tip as a
  PNG inside a tar. The group is a zip of two: "Rough pencil" (a readable round tip) and
  "Locked ink" (its material in a container we can't read, so it comes in round). No
  Clip Studio brush data is in them.
- `ibispaint-hb.png`: an ibisPaint brush QR code ("hb", 10 px, at most 120 px), from
  WhatTheBrush by pawfetticious (https://github.com/pawfetticious/WhatTheBrush,
  samples/experiments/001-export-determinism/hb_20261129160747.png), MIT licence:
  Copyright (c) 2026 pawfetticious. The IPBZ field offsets read in `ibispaint.rs` are
  that project's published findings (FORMAT.md).
