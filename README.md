# Color glyph draw order in GPUI

The probe links a prebuilt GPUI `7f73dec971bfbb0be7742f8819d113a6368c4b44` release library. It extracts `State::text` from Loom `4751b809c2827a49e90b0a2fbe194ddcafcc28f7` and the candidate working tree. Both run against the same real `gpui::Scene`, `State::sprite`, mask, glyph and record types. The Metal texture is replaced by a tile holder with explicit page and glyph IDs. No graphics device is needed.

## Reproduce

Use Python 3.11+, Git, and the same installed Rust toolchain as the prebuilt dependencies. The Loom checkout must contain the base commit and the proposed guard in `Devkit/gpui/src/v2/paint.rs`. From this directory, substitute your checkout for `LOOM`:

```text
python run.py LOOM --check-only
python run.py LOOM --memory
```

The first command runs both controls and all order checks. The second also times scene building and measures working sets. `--memory` and optional `--cpu N` require `psutil`; omit both for a standard-library-only timing run. The latter option selects one logical CPU on systems supporting process affinity. To reuse a different release directory, pass `--release RELEASE_DIR`. The script accepts `deps` and per-package `build/*/*/out` layouts and checks the GPUI dependency file for the pinned checkout prefix. It invokes `rustc --edition=2024 -O` directly. Outputs, including the extracted methods, go under `out/`.

## Oracle

`C(n)` and `M(n)` denote color and monochrome sprites on page `n`. The probe iterates `Scene::batches()` after `finish()` and reads the corresponding real sprite ranges. Every visible glyph must occur once. Monochrome sprites share a parent order and keep GPUI's existing page sort. For overlapping pairs, monochrome precedes color, and color follows input order. Disjoint colors may be batched freely. The fixture adds overlapping images before and after each record, checks the retained text reference, and reuses the scene between cases.

The unguarded base must fail on three coincident color glyphs on pages `1,0,1`: glyph IDs draw as `2,1,3`. The candidate must draw `1,2,3`. The exhaustive matrix is all five-glyph strings over `M0,M1,C0,C1,C2`, seven geometries (including edge contact, chain overlap, clipping and fully hidden text), and depths 0, 1 and 3. A separate case checks three overlapping sibling text records.

## Cost

Each synthetic frame contains 24 rows of 64 glyphs, each 8 by 8 pixels. The ordinary case has four color glyphs per row on one page. Sparse uses color pages `1,0,1,1` among 60 monochrome glyphs. Alternating uses only color glyphs on pages `1,0,1,0,...`. Spacing is 10 pixels except in overlap, where it is 4. Timing includes clearing reusable storage, drawing the records, finishing the scene and counting batches. Each side warms up for 100 frames, then runs six ABBA rounds of 300 frames per sample. Values are medians of 12 samples per side.

For memory, each fresh process holds the same prebuilt input and 128 empty scenes at the first sample, then populates those scenes three times before the second sample. The median RSS increase over four processes per side includes allocator and working-set effects. Divide by 128 only as an approximation of per-scene cost. This is CPU-side storage; there are no atlas uploads or GPU timing measurements.

`results.txt` records the tested method hashes, negative control, order traces and raw samples on Windows x64, Intel Core i5-10400F, logical CPU 8. The sparse and alternating cases exercise page changes without overlap. The overlapping stress case deliberately puts a differently colored glyph on top of the preceding one at each step: the base reorders those glyphs. Batch counts are scene batches, not measured GPU submissions.
