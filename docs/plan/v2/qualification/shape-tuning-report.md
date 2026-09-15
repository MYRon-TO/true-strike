# Shape tuning report

## Step 5 scope and frozen identity

This report freezes the shape prototype using only the committed `synthetic` group and the local `tuning` group. Group loading validates all manifest metadata (including the ban on qualification template references), but opens and hashes image files only for the selected group. Thus the tuning run does not open qualification paths or inspect qualification image bytes. The CLI accepts only `synthetic` and `tuning`, explicitly rejects `--group qualification` before loading a manifest, and no qualification command was executed in this step.

- Synthetic manifest SHA-256: `d5150730d7b3e9bed90e4998b8549c1e960968517388bf060d8f2bf8f3efe56b`
- Local real manifest SHA-256: `304acdd47705b9ed324724bea8c6483d5895e0a839baa74a657336459b4fccba`
- Synthetic reference: `synthetic-standard` (`standard.pgm`)
- Tuning reference: `tuning-base` (`base.ppm`)
- Unified real ROI: `x=4, y=4, width=567, height=567` in each 575×575 image
- Real mapping: tuning `base`, `micro-move`, `violent-rotate`, `square`; held-out qualification uses the corresponding `-2` names.

The ignored local manifest records the P6 PPM hashes, source PNG hashes, same-name FFmpeg lossless RGB24 conversion commands, dimensions, capture metadata, expected labels, mapping, and ROI. Original PNG and derived PPM assets remain ignored and untracked.

## Frozen constants

| Constant | Frozen value |
| --- | ---: |
| low edge threshold | 112 |
| high edge threshold | 224 |
| maximum match distance | 3.0 px |
| minimum edge coverage | 0.77 |
| maximum missing ratio | 0.23 |
| extra-edge score coefficient | 2.0 (unchanged) |
| maximum translation X/Y | 15 px / 15 px (user-authorized Step 6 revision; hard cap 16 px unchanged) |
| maximum rotation | 5.0° (unchanged; hard cap 8.0° unchanged) |

Only approved calibration dimensions changed. The fixed preprocessing pipeline, template format, candidate ordering, search limits, score output, and output semantics were not changed. Thresholds 96/192 made the real micro-move coverage 0.693737 and failed its label; provisional 128/256 did not produce the required synthetic dense overflow. The selected 112/224 pair produces the required dense extraction classification while preserving a tuning micro-move coverage of 0.774866. Coverage/missing limits 0.77/0.23 separate that sample from synthetic partial-missing (0.758140/0.241860) and similar-wrong (0.713953/0.286047).

## ROI selection

ROI selection used tuning data only. The ordered candidates were insets 4, 8, 16, 24, 32, 48, and 64 pixels. The first attempt, inset 4, extracted the reference, retained a tuning micro-move match, and caused tuning-square edges to touch the ROI boundary, so selection stopped. No qualification image or result participated. The resulting normalized ROI rasterizes exactly to `x=4, y=4, width=567, height=567`.

## Tuning results

Command: `cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group tuning`

| Sample | Expected / actual | Score | tx | ty | rotation | coverage | missing | extra | Decision |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| tuning-base | match / match | 0.000000 | 0 | 0 | 0 | 1.000000 | 0.000000 | 0.000000 | pass |
| tuning-micro-move | match / match | 2.221215 | 6 | -8 | -5 | 0.774866 | 0.225134 | 0.246435 | pass |
| tuning-square | extraction_touches_roi_border / same | n/a | n/a | n/a | n/a | n/a | n/a | n/a | pass |
| tuning-violent-rotate | no_match / no_match | 6.434915 | 15 | -1 | 2 | 0.308494 | 0.691506 | 0.756295 | pass |

## Synthetic results

All 14 samples passed through production extraction/matching algorithms with the revised 15 px translation defaults. Metrics-bearing results were: standard 0.000000; translations ±(5,4) 0.000000; rotations −3.75°/4.00° scored 0.258140/0.276744; extra-edges 3.062769; partial-missing 1.934884; rotation-over-limit 3.547010; similar-wrong 2.625267; translation-over-limit 1.777775. Dense, empty, sparse, and touching-border produced their exact extraction labels (`too_many`, `no_edges`, `too_few`, and `touches_roi_border`).

## Freeze decision and qualification isolation

Synthetic classifications and tuning classifications both pass with the values above, so these constants are frozen for Step 6. The CLI fails on any expected/actual mismatch and keeps report order stable by sample ID. `--group qualification` remains disabled with `qualification group is disabled until step 6`; it is not an accepted Step 5 execution path. Selected-group SHA-256 validation occurs before image loading, and the isolation regression test proves tuning loading succeeds with a nonexistent qualification image path while qualification metadata constraints still apply. No qualification metrics or classifications appear in this report.
