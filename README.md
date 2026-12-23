# GPUI v2: picture lifetimes while a frame waits to paint

This is a Windows CPU reproduction for [Loom #630](https://github.com/TelegramMessenger/Loom/issues/630). Download this evidence branch into a **separate directory**. From a Loom checkout containing both revisions:

```powershell
python -m pip install psutil
python ..\evidence\run.py --base b760c7b38441ba4652ed603e7a03bd7e643774ec --head 3c5544647288707ea25ae1e79a5e4c93c5466467 --runs 6
```

The script uses Git, Python 3, `psutil` (Windows peak working set) and `rustc --edition=2024 -O`. The recorded run used Windows 11 x64, Python 3.13, psutil 7.2.2 and rustc 1.99.1. It generates the two programs and overwrites `results.json` beside the script. `measurements.txt` is the captured test and measurement output. The two failures on the base are expected.

## Scope

`run.py` reads the actual frame parser, list, damage calculation, resource ownership, staging, prepare, paint cache and image/text paint paths from each revision with `git show`. It uses the same regression cases from the head checkout on both sides. `probe.rs` submits the wire frames. `standins.rs` supplies just enough renderer interfaces to run the selected paths on Windows. It copies each upload into an owned backing buffer and counts allocated bytes at insert and removal. The simple pixel reader is for the selected solid samples and models the layer ordering of overlapping sprites. It does not implement the Metal renderer, filtering, atlas packing, asynchronous GPU completion or the full scene order algorithm.

Peak backing bytes are **live uploaded pixels** in this harness. Peak working set is for each entire harness process, including input bytes. Neither number measures the application's footprint. In particular, Metal can hold an encoded texture until outstanding commands finish. The native tests in the PR use a headless Metal surface on macOS:

```sh
cd Devkit/gpui
cargo test --release --locked --lib a_skipped_frame_releases_only_the_pictures_it_drops -- --test-threads=1
cargo test --release --locked --lib color_glyphs_keep_paint_order_when_a_picture_page_is_reused -- --test-threads=1
```

## Workloads

Each picture is 2048 × 1536 BGRA (12 MiB). Runs are fresh processes in alternating order. Each retains the same number of uploads on both revisions, checks the first and last pixel of each drawn backing buffer, and verifies every upload is released on teardown.

| Case | Description | Peak buffers, MiB | Median process peak working set, MiB |
| --- | --- | ---: | ---: |
| `queued 1` | Paint A, stage B, paint C | 36 → 24 | 52.05 → 40.03 |
| `queued 4` | Same with four pictures | 144 → 96 | 196.11 → 148.08 |
| `release 4` | Stage an empty list, release handles, then upload replacements | 96 → 48 | 148.09 → 100.05 |
| `mixed 4` | Replace two pictures; carry two through `KEEP` | 96 → 72 | 124.08 → 100.05 |
| `drawn 4` | Paint all three generations | 96 → 96 | 148.08 → 148.08 |

The fourth case checks that still-referenced generations survive. The final control still needs both generations while validating an incoming frame. The separate ownership test covers all 64 subsets of three pictures and three glyphs, with handles released. A pending scene is also retried after a rejected update.
