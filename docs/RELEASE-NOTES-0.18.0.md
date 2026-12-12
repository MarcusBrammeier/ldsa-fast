# ldsa-fast 0.18.0 — release notes

**DSDIFF and library release.** GPL-3.0 SIMD encoder and threaded reader for
[LDSA](https://github.com/MarcusBrammeier/ldsa). The encoder and the wire
format are unchanged from 0.17.0; output is byte-identical. This release adds
DSDIFF input, recursive batch encoding, a canonical audit path, and inherits
the core's four-chain multichannel decode and DSF-writer fix.

## What changed

- **DSDIFF input.** `ldsa-fast input.dff out.ldsa` now works. The source is
  detected by magic (`DSD ` or `FRM8`), not by file name; `.dff` uses the
  existing `DffStream` zero-copy path. `--verify` skips the ID3 comparison for
  a source that cannot carry a tag and rejects a stray metadata chunk.
- **Batch mode.** `ldsa-fast DIR OUTDIR` recurses over every `.dsf` and `.dff`
  under `DIR`, mirrors the relative paths into `OUTDIR`, and prints one line
  per file plus a total. Non-audio files (artwork, `.cue`, `.log`, `.txt`) are
  ignored. Any failed file is reported and the process exits 1. Directory
  input is encode-only; `audit` and `unpack` take one archive.
- **Canonical audit.** `audit` asks the decoder for canonical MSB-first bytes
  (`pipeline(..., canonical=true)`) and hashes with
  `ldsa_core::canonical::AudioHasher::new_canonical`, removing the per-byte
  reverse pass that used to undo the decoder's DSF-order output.
- **Inherited from `ldsa-core` 0.18.0:** four-chain 4/6/8-channel decode (4ch
  whole, 6ch 4+2, 8ch 4+4) and the `DsfWriter` fix that makes a DFF-sourced
  archive unpack to a valid LSB-first `.dsf`.
- **Not in this release:** SHA-NI / ARMv8 SHA2 acceleration; hardware SHA is a
  commercial-tier feature.

## Measured on the reference host

Intel Core i5-9500 (6c/6t), Linux 7.0.14, 0.17.0 vs 0.18.0, alternating runs,
medians of three for 6-thread rows. 6-channel figures use a 559,742,976-byte
5.1 DSD64 payload.

| Operation | 0.17.0 | 0.18.0 | delta |
|---|---:|---:|---:|
| Unpack 6ch, 1 thread | 21.6 MB/s | **24.2 MB/s** | +12.2% |
| Unpack 6ch, 6 threads | 114.2 MB/s | **130.6 MB/s** | +14.4% |
| Audit 6ch, 6 threads | 105.4 MB/s | **121.0 MB/s** | +14.8% |
| Audit stereo, 6 threads | 109.4 MB/s | **123.6 MB/s** | +13.1% |

Decoded output is byte-identical at 1 and 6 threads. A 6-channel `.dff` archive
audits to the same canonical SHA-256 as the `.dsf` archive
(`84735153bee3af37…0f4a29`), and unpacking that `.dff` archive back to `.dsf`
matches the source payload byte for byte.

## Encode

Encoder output is byte-identical to 0.17.0 (`cmp` on a 96 MB stereo source),
and batch mode uses the same per-file encoder. The 179-file library sweep
reported 2.34× WavPack `-h` at 6 threads and 3.7% smaller output.
