# Changelog

## 0.16.1 — 2026-12-11

Documentation patch. No code, output or speed change; archives are
byte-identical to 0.16.0. Refreshes the crates.io README (the determinism row no
longer claims parity with 0.14.1) and the release notes (18 tests, seven studio
DSD256 files). Requires `ldsa-core` 0.16.0.

## 0.16.0 — 2026-12-11

Density release. Requires `ldsa-core` 0.16.0. Drops the 1e-3 diagonal loading in
the LPC fit and rounds `p8`; wire revision 2 and the decoder are unchanged.
Public 10-file set −3.60% (now 1.03% smaller than WavPack `-h`), quiet DSD64
−8.34%, DSD128 sample −1.99%. Speed unchanged.

## 0.15.0 — 2026-12-11

Throughput release: persistent encode pipeline (+45% at 6t), lockstep decode
inherited from core 0.15.0, word-wise `pack_bits`. Output byte-identical to
0.14.1.

## 0.14.1 — 2026-12-10

Patch release. Requires `ldsa-core` 0.14.1; encoder output and wire unchanged.

- `unpack --threads` is validated as 1..=64 instead of silently clamping
  (0.14.0 rejected 0 and >64 on `encode`/`audit` but not `unpack`).
- `verify` returns the worker's error message once; the `frame N: frame N:`
  double prefix is gone.

## 0.14.0 — 2026-12-10

Requires `ldsa-core` 0.14.0 (LDSAM v3). The container wire and encoder output
are unchanged.

- **`--verify` no longer serializes.** `verify_stream_parallel` reused the
  ordered `decode::pipeline` instead of its own per-worker `sync_channel(2)`
  pool, which drained worker 0 before touching worker 1. Verification now runs
  at the same scaling as `audit`.
- **Reader/worker failures can no longer pass as CLEAN.** A panicking reader is
  surfaced as an error sentinel, and `audit` fails when the decoded frame count
  differs from the superblock.
- **Windows temp files:** `unpack` drops the writer before unlinking a failed
  temp file, so a decode error no longer leaves a `*.tmp` behind on a sharing
  violation.
- **Tag reads are capped:** `read_dsf_tag` refuses a DSF tag length above
  `EXT_MAX` instead of allocating whatever the header claims.
- `unpack` errors use the worker's message once (no more `frame 0: frame 0:`);
  `--threads` is validated as 1..=64 rather than clamped.
- The sanitized reference benchmark is in the core repository's
  `docs/BENCHMARKS.md`; the harness is shared with the `ldsa` repository.

## 0.13.1 — 2026-12-10

- **`ldsa-fast audit` no longer underflows its frame counter.** A reader-level
  error (bad layout, oversized span, truncated read) is reported as the
  `u64::MAX` sentinel and counted as `bad` without counting a frame, so
  `frames - bad` panicked in debug and wrapped to 18446744073709551615 in
  release. The count now uses `saturating_sub`. `ldsa audit` gets the same
  defensive change.
- **`ldsa-fast unpack` rejects extra positional arguments** instead of ignoring
  them.
- Docs/manifests: README licence badge points at `LICENSE-GPL-3.0` (was a 404);
  description, `Cargo.toml` dependency comment, `COMMERCIAL.md` and README
  subtitle now say encoder **and** threaded `audit`/`unpack`; benchmark version
  range covers 0.13.x.
- `fuzz.yml` has a `concurrency` group, so pushing `main` and its tag no longer
  starts two identical 45-minute fuzz runs.

## 0.13.0 — 2026-12-10

Encoder and wire unchanged. Adds the threaded reader that moved out of the
permissive CLI.

- New `ldsa-fast audit` and `ldsa-fast unpack` subcommands (DSF or `--dff`).
  Same strict preamble (`ldsa_core::stream::plan_file`) and decoder as the
  reference CLI; only `--threads` differs.
- Public `decode` module (`audit`, `unpack`, `AuditReport`).
- Requires `ldsa-core` 0.13.0 for `ldsa_core::stream`.
- Threaded `audit`/`unpack` scale with `--threads`; benchmark results are not
  published, run the harness locally.

## 0.12.1 — 2026-12-10

- Clamp zero probability bytes in `p11` and every fused encode entry point; a
  hand-built `FirModel` with a zero entry no longer hangs. Covered by a unit
  test.
- `encode_fir_with_stride` runs `validate` and refuses an inconsistent
  `Container` instead of writing it.
- Windows: the streaming encoder replaces an existing output file; it used to
  fail the rename and delete the finished temp file.
- CI fuzz runs the `decode_differential` target.
- `fast_bench` stops the clock before decode/verify, so the scaling figure is
  like-for-like.
- Docs/manifest: README badges, temp-file name and `LDSA_PRED_SIMD` values,
  docs.rs homepage, public `PROBS_STRIDE` (rustdoc link), benchmark version
  range.
- Windows release archives are `.zip`; added a Code of Conduct and a pull
  request template; repository topics and homepage are set.

## 0.12.0 — 2026-12-10

Encoder and wire unchanged. Adds a tag-triggered multi-platform release
workflow with checksums and provenance, a docs.rs example, and encoder-side
security reporting through this repository.

## 0.11.1 — 2026-12-10

- **Verification.** The streaming verifier compares superblock metadata, the
  `LEND` footer and the source metadata against the encoded audio, not just
  frame payloads.
- **Fuzzing.** The differential target builds valid `Container`s from fuzzer
  bytes, so the SIMD kernels actually run; a second target decodes and
  re-encodes the core conformance vectors.
- **Bounds.** `frame_bytes` above 65,536 is refused before encoding, and
  index/tag offset conversions are checked on 32-bit targets.

## 0.11.0 — 2026-12-09

First public release after the repository history reset. Built against
`ldsa-core` 0.11.0 (caret `0.11.x`). The audio wire is unchanged; this crate
adds no format of its own and writes the same bytes as the scalar core.

- **Temp file scoping.** Output goes to `OUT.<pid>.<nanos>.tmp` and is renamed
  only on success, so concurrent encodes cannot clobber each other and a failed
  encode leaves no partial output.
- **Source guard.** The input/output comparison canonicalises both paths, so a
  relative spelling or a symlink to the source is rejected.
- **`--threads`** is clamped to 1..=64, matching `ldsa`.
- **`LDSA_PRED_SIMD=off|scalar|branched`** is honoured by the fused encoder
  path, not only by `predict_bins`.
- **Benchmark binary** is behind the `bench` feature, so `cargo install
  ldsa-fast` installs only `ldsa-fast`.
- **Packaging:** publish `ldsa-core` 0.11.0 first. 0.10.0 was yanked; 0.11.0
  attaches the Linux gnu/musl tarballs and `SHA256SUMS`.

## 0.10.0 — yanked

Never published as a working release; see `ldsa` 0.11.0 release notes.
