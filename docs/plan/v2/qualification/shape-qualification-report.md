# Shape Step 6 qualification report

## Status and immutable inputs

**Step 6 is complete under an explicit user waiver of the reference-industrial-PC gate.** The reference industrial PC was unavailable; the user approved the current development machine’s release results as the Stage 4 qualification basis. This waiver is not reference-device evidence. The first held-out classification failure remains preserved below, followed by the single user-authorized retry after confirmed capture translation error.

- Code baseline: `8b388306f71d6894bae8d28e9903b23af912b6cd` (working tree dirty with this Step 6 implementation)
- Step 5 freeze: `bf90e5b`; tuning reference `tuning-base`
- Local manifest SHA-256: `304acdd47705b9ed324724bea8c6483d5895e0a839baa74a657336459b4fccba`
- Frozen ROI: `(4,4,567,567)`; low/high `112/224`; maximum match distance `3.0`; minimum coverage `0.77`; maximum missing `0.23`; extra coefficient `2.0`
- The command validates the actual `tuning-base` file and every selected qualification file against this one manifest. Qualification entries are prohibited as references.

## First one-time held-out result — current development machine (preserved)

Command (executed exactly once):

```bash
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group qualification
```

| ID | Expected / actual | tx, ty, rotation | score | coverage | missing | extra | ms | result |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| qualification-base | match / no_match | 8, -8, -1.00 | 4.412309 | 0.369119 | 0.630881 | 0.627899 | 29.340 | fail |
| qualification-micro-move | match / no_match | 8, 1, -2.75 | 4.368863 | 0.378907 | 0.621093 | 0.626332 | 30.633 | fail |
| qualification-square | no_match / no_match | -8, -8, -5.00 | 8.000000 | 0.067888 | 0.932112 | 0.921088 | 25.971 | pass |
| qualification-violent-rotate | no_match / no_match | 8, 5, 5.00 | 5.363787 | 0.437954 | 0.562046 | 0.616111 | 30.332 | pass |

**First-run classification failed (2/4 passed).** This evidence is immutable. The later retry was user-authorized after confirmed capture translation error; it does not erase or rewrite this result.

## User-authorized qualification retry — current development machine

Before this retry, synthetic and tuning regressions both passed with the revised defaults. This was the single authorized retry of the same four qualification identities and labels. No further retry or parameter adjustment is permitted.

Command:

```bash
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group qualification
```

| ID | Expected / actual | tx, ty, rotation | score | coverage | missing | extra | ms | result |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| qualification-base | match / match | 13, -11, 0.00 | 0.722836 | 0.946321 | 0.053679 | 0.042136 | 63.701 | pass |
| qualification-micro-move | match / match | 13, 1, 1.75 | 1.360694 | 0.883486 | 0.116514 | 0.123511 | 64.010 | pass |
| qualification-square | no_match / no_match | -14, -15, -3.25 | 8.000000 | 0.073255 | 0.926745 | 0.914286 | 58.676 | pass |
| qualification-violent-rotate | no_match / no_match | 10, 5, 5.00 | 5.104764 | 0.454689 | 0.545311 | 0.583063 | 62.419 | pass |

**Authorized retry classification passed (4/4).** Compared with the first run, both positive captures changed from no-match to match when the search could reach tx=13; both negative labels remained no-match. Defaults are translation X/Y 15 px and rotation 5°, with hard caps 16 px and 8° respectively. ROI, thresholds 112/224, decision thresholds, extra coefficient, identities, and labels are unchanged.

## Current development machine performance and cancellation

This is not reference-device qualification. Host: Intel Core i5-14600KF (14 cores/20 threads), 33,467,559,936 bytes RAM; Linux `7.1.9-zen1-2-zen` x86_64; rustc `1.96.1 (31fca3adb 2026-06-26)`, LLVM 21.1.8. Build was Cargo `--release`, default target features.

`--max-workload` used the production matcher with a 1280×720 RGB Frame, a validated 8192-point template, ±16 px translation and ±8° rotation. The refreshed release execution took **271.690 ms**, passing the 30 s current-machine gate.

`--cancellation` injected cancellation at every approved class and observed no partial result. Refreshed latencies in ms: ROI 0.000; horizontal smooth 0.000; vertical smooth 0.000; Sobel/NMS 0.000; hysteresis 0.180; before template 0.120; distance forward 0.000; distance reverse 0.000; search batch 0.117; reverse candidate 0.148; before output 0.151. Maximum **0.180 ms**, below the 250 ms target and 10 s hard gate on this machine.

## Resource formula

For `P = width × height`, `N = template points`, code function `resource_bytes` conservatively reports:

- gray `P`; horizontal/vertical smoothing `2P`;
- magnitude/direction/NMS `5P`;
- edge flags plus worst-case hysteresis queue `P × (1 + sizeof(usize))`;
- distance map `P`;
- candidates/dedup `16,384 × 64`;
- reverse marks/transformed points `P + 8N`.

At `P=921,600`, `N=8,192`: 921,600; 1,843,200; 4,608,000; 8,294,400; 921,600; 1,048,576; and 987,136 bytes respectively. The conservative summed cross-check is **18,624,512 bytes**. Unit tests cross-check category values and the sum against code constants.

## Reference industrial PC — explicitly waived

No reference industrial PC environment or output was supplied. After the local classification retry, maximum-workload, cancellation and resource checks passed, the user explicitly waived this device gate and accepted the current development-machine release results for Stage 4. The report must not represent these measurements as reference-industrial-PC results.

## Reproduction

```bash
# qualification executions consumed; do not rerun (the CLI entry is permanently closed)
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --max-workload
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --cancellation
cargo test -p true-strike-vision && cargo test -p true-strike-tools --all-features --lib
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

The historical classification implementation and evidence remain retained, but `--group qualification` now fails before manifest or image access with `qualification executions consumed; do not rerun`.
