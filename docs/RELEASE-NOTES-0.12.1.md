# ldsa-fast 0.12.1 — release notes

Patch release. The encoder is unchanged: output remains byte-identical to
`ldsa-core` for the same input, and no wire revision changes.

This release closes the findings of the independent 0.12.0 audit that affect
this crate.

## Encoding

- **Zero probability bytes are clamped.** `p11` and every fused entry point
  (`pack_fused_into`, and through it the AVX2 and NEON kernels) previously read
  `m.probs[bin]` directly; a caller-built `FirModel` with a zero entry hung the
  encoder. The clamp happens once on entry, so no inner loop changes. This was
  reachable only through the Rust API: `FirModel::from_bytes` rejects a zero
  entry on the wire, so no file could trigger it. Covered by a unit test.
- **`encode_fir_with_stride` validates its input.** A hand-built `Container`
  with out-of-order frames is refused instead of being written as an archive the
  decoder rejects.

## Windows

- **The streaming encoder replaces an existing output file.** `std::fs::rename`
  fails when the destination exists on Windows; the encoder now removes it
  first, as the CLI already did. Previously the rename failed and the finished
  temp file was deleted.

## Tooling

- **CI fuzz runs `decode_differential`.** The target and its corpus existed but
  the workflow only ran `differential`.
- **`fast_bench` stops the clock before decode/verify**, so the multi-thread
  scaling figure is like-for-like with the single-thread loop.
- **DSDIFF writes use fully checked size arithmetic** in the shared core.

## Docs and packaging

- README badges; corrected temp-file name (`OUT.<pid>.<nanos>.tmp`) and the
  `LDSA_PRED_SIMD` value list; docs.rs homepage.
- `PROBS_STRIDE` is public, which resolves the rustdoc link warning.
- Benchmark version range updated.
- Windows release archives are `.zip`; added `CODE_OF_CONDUCT.md` and a pull
  request template; set repository topics and homepage.
