# ldsa-fast 0.11.0 — release notes

Minor release. Built against `ldsa-core` 0.11.0 (caret `0.11.x`), which carries
the revision-1 read fix and LDSAM v2. The audio wire and encoder output are
unchanged; only the optional LDSAM sidecar format moved to v2.

## Fixes

- PID-scoped temp file (`OUT.<pid>.tmp`) instead of a fixed `OUT.tmp`, so
  concurrent encodes cannot clobber each other.
- The source/overwrite guard canonicalises both paths; `./file.dsf` and a
  symlink to the source are rejected, not just an exact string match.
- `--threads` is clamped to 1..=64, matching `ldsa`.
- `LDSA_PRED_SIMD=off|scalar|branched` is honored by the fused encoder path,
  not only by `predict_bins`.
- The benchmark binary is behind the `bench` feature, so `cargo install
  ldsa-fast` installs only `ldsa-fast`.

## Packaging

- Publish `ldsa-core` 0.11.0 first so the core CLI and decoder carry the
  revision-1 fix. This crate's caret dependency is `0.11.x`; encoding is
  unchanged and does not use the reader.
- 0.10.0 was yanked. 0.11.0 attaches the Linux gnu/musl tarballs and
  `SHA256SUMS`; the 0.9.1 binary must not be paired with a 0.10.x core.
