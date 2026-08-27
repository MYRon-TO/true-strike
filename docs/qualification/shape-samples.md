# Shape sample manifest and dependency review

## Asset boundary

`tests/fixtures/shape/manifest.json` is schema version 1. Every entry has a unique ID, one of the closed groups `synthetic`, `tuning`, or `qualification`, a closed expected classification (`match`, `no_match`, `extraction_no_edges`, `extraction_too_few_edges`, `extraction_too_many_edges`, or `extraction_touches_roi_border`), source type, relative path, lowercase SHA-256, pixel dimensions, an in-bounds ROI, and a non-empty reason. Real entries additionally require device, mode, lighting, and allowed-variation metadata.

Committed PGM files are deterministic synthetic inputs only. Extraction fixtures use dedicated labels for no edges, too few edges, too many edges, and contours touching the ROI border rather than normal match outcomes. Independent over-limit fixtures cover both translation and a deterministic 15-degree rotation. Real tuning and qualification images default to `data/git-no-track/shape/`; they must not be represented as synthetic evidence or added to the repository without explicit approval. The qualification command checks metadata, file presence, and digest, then reports `algorithm-not-run`; it does not claim an algorithm result.

Reproduce the check with:

```bash
cargo run --example shape_qualification -- --check-manifest tests/fixtures/shape/manifest.json
```

## Step 5 frozen sample sets

The committed synthetic manifest hash is `d5150730d7b3e9bed90e4998b8549c1e960968517388bf060d8f2bf8f3efe56b`; `synthetic-standard` is its sole `template_reference`. The ignored real manifest hash is `304acdd47705b9ed324724bea8c6483d5895e0a839baa74a657336459b4fccba`; `tuning-base` is its sole reference and qualification entries are forbidden from being references.

The real sample mapping is tuning `base.png`, `micro-move.png`, `violent-rotate.png`, and `square.png`, with held-out qualification counterparts named `base-2.png`, `micro-move-2.png`, `violent-rotate-2.png`, and `square-2.png`. All were converted without scaling to same-name binary P6 PPM. Their manifest records both source and derived SHA-256 values and the reproducible command `ffmpeg -i NAME.png -frames:v 1 -pix_fmt rgb24 -f image2 NAME.ppm`. All real images are local-only under `data/git-no-track/shape/`.

A tuning-only ROI selection froze the same ROI for every real sample: `x=4, y=4, width=567,height=567`. The first ordered tuning attempt (4-pixel inset) preserved the micro-move match and made square touch the ROI boundary; no held-out image was inspected. Frozen algorithm values and all Step 5 results are in [shape-tuning-report.md](shape-tuning-report.md). Step 6 qualification evidence is recorded below.

## Step 6 qualification evidence

The preserved first held-out run (2/4), the user-authorized retry after confirmed capture translation error (4/4), refreshed current-development-machine performance/cancellation/resource evidence, and the explicitly waived reference-industrial-PC gate are recorded in [shape-qualification-report.md](shape-qualification-report.md). Both permitted qualification executions are consumed; the frozen qualification command must not be run again.

## Dependency review

Reviewed against the resolved `Cargo.lock` and `cargo tree`:

| Direct dependency | Version | License | New transitive dependencies | Build script | Native/system library |
| --- | --- | --- | --- | --- | --- |
| `base64` | 0.22.1 | MIT OR Apache-2.0 | none | none | none |
| `crc32fast` | 1.5.0 | MIT OR Apache-2.0 | none (already present transitively) | Rust-only script queries `rustc --version` to select an intrinsic cfg | none |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 | `digest` 0.10.7, `block-buffer` 0.10.4, `crypto-common` 0.1.7, `generic-array` 0.14.7, `typenum` 1.20.1, `cpufeatures` 0.2.17 | `generic-array` has a Rust-version cfg script; all others declare no build script | none |

All listed transitives are MIT or MIT OR Apache-2.0. `sha2` default features do not enable assembly. The reviewed dependency subtree contains no `links` declarations, C/C++ compilation, GPU runtime, random-number library, parallel framework, or system-library lookup. The two build scripts only inspect compiler capability/version and are accepted as portable Rust build-time behavior.
