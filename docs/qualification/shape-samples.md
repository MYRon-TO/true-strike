# Shape sample manifest and dependency review

## Asset boundary

`tests/fixtures/shape/manifest.json` is schema version 1. Every entry has a unique ID, one of the closed groups `synthetic`, `tuning`, or `qualification`, a closed expected classification (`match`, `no_match`, `extraction_no_edges`, `extraction_too_few_edges`, `extraction_too_many_edges`, or `extraction_touches_roi_border`), source type, relative path, lowercase SHA-256, pixel dimensions, an in-bounds ROI, and a non-empty reason. Real entries additionally require device, mode, lighting, and allowed-variation metadata.

Committed PGM files are deterministic synthetic inputs only. Extraction fixtures use dedicated labels for no edges, too few edges, too many edges, and contours touching the ROI border rather than normal match outcomes. Independent over-limit fixtures cover both translation and a deterministic 15-degree rotation. Real tuning and qualification images default to `data/git-no-track/shape/`; they must not be represented as synthetic evidence or added to the repository without explicit approval. The qualification command checks metadata, file presence, and digest, then reports `algorithm-not-run`; it does not claim an algorithm result.

Reproduce the check with:

```bash
cargo run --example shape_qualification -- --check-manifest tests/fixtures/shape/manifest.json
```

## Dependency review

Reviewed against the resolved `Cargo.lock` and `cargo tree`:

| Direct dependency | Version | License | New transitive dependencies | Build script | Native/system library |
| --- | --- | --- | --- | --- | --- |
| `base64` | 0.22.1 | MIT OR Apache-2.0 | none | none | none |
| `crc32fast` | 1.5.0 | MIT OR Apache-2.0 | none (already present transitively) | Rust-only script queries `rustc --version` to select an intrinsic cfg | none |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 | `digest` 0.10.7, `block-buffer` 0.10.4, `crypto-common` 0.1.7, `generic-array` 0.14.7, `typenum` 1.20.1, `cpufeatures` 0.2.17 | `generic-array` has a Rust-version cfg script; all others declare no build script | none |

All listed transitives are MIT or MIT OR Apache-2.0. `sha2` default features do not enable assembly. The reviewed dependency subtree contains no `links` declarations, C/C++ compilation, GPU runtime, random-number library, parallel framework, or system-library lookup. The two build scripts only inspect compiler capability/version and are accepted as portable Rust build-time behavior.
