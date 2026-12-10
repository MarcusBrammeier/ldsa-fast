# ldsa-fast 0.11.1 — release notes

Patch release. Built against `ldsa-core` 0.11.1 (caret `0.11.x`). Encoding is
unchanged and the output remains byte-identical to the scalar core.

## Fixes

- **Verification now covers metadata.** The streaming verifier compares the
  superblock's rate, channels, bit order, bit count and channel layout against
  the source DSF, checks the `LEND` footer when present, and compares the source
  metadata against the output's `ID3 ` chunk. Previously only frame payloads
  were compared.
- **`frame_bytes` above 65,536 is refused before encoding** instead of failing
  after the whole file had been processed.
- **Temp files and offsets** use unique names, are removed on failed renames,
  and index/tag sizes are checked on 32-bit targets.
- **SIMD override is cached** once per process; the fused AVX2/NEON kernels no
  longer take the global environment lock per channel.
- **The losing FIR fallback is gone.** A candidate that overruns its 1.25×
  buffer cannot beat the raw tag, so it is no longer encoded twice.
- **The differential fuzzer actually runs.** It builds valid containers from
  fuzzer bytes, and a second target round-trips the core conformance vectors.

## Packaging

- Publish `ldsa-core` 0.11.1 first. The caret dependency is `0.11.x`.
- Linux gnu/musl tarballs and `SHA256SUMS` are attached to the 0.11.1 release.
