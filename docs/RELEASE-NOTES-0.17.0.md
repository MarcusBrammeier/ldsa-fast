# ldsa-fast 0.17.0 — release notes

**Decode release.** GPL-3.0 SIMD encoder and threaded reader for
[LDSA](https://github.com/MarcusBrammeier/ldsa). 0.17.0 pairs two queued frames
per worker and decodes four tag-2 chains at once; the encoder and the wire
format are unchanged from 0.16.x.

## What changed

- **Two-frame workers.** When a second frame job is already queued, the worker
  calls `ldsa_core::frame::decode_frame_image_pair_into` and decodes both stereo
  frames (four channels) in one loop. Waiting for a second job is never
  required: at end-of-file or behind a slow reader the worker decodes the single
  frame as before. Mono, multichannel and tag-0/1 fallback frames also use the
  existing single-frame path.
- **Inherited from `ldsa-core` 0.17.0:** `ScaledLut` (bin scale folded into the
  decode table), 8-byte range-decoder refill, and the four-chain decoder.
- Encoder output is byte-identical to 0.16.x; differential fuzzing still covers
  the core-vs-fast decoder seam.

## Measured on the reference host

i5-9500 (6c/6t), Linux 7.0.14, warm page cache, medians of 5. Same DSD64 track
as the core notes (136.0 MB) and DSD128 archive (85.9 MB).

| Operation | 0.16.1 | 0.17.0 | delta |
|---|---:|---:|---:|
| Unpack 1t (DSD64) | 6.343 s · 21.4 MB/s | 4.907 s · **27.7 MB/s** | −22.6% |
| Unpack 6t (DSD64) | 1.222 s · 111 MB/s | 0.972 s · **140 MB/s** | −20.5% (best 151) |
| Audit 6t (DSD64) | 1.305 s | 1.105 s | −15.3% |
| Unpack 1t (DSD128) | 7.283 s | 5.673 s | −22.1% |

WavPack 5.8.1 on the same DSD64 track: `wvunpack --threads=1` 16.2 MB/s, default
multithreaded 45.4 MB/s — LDSA 0.17.0 is **1.71×** and **3.08×** respectively.

## Compatibility

- Requires `ldsa-core` 0.17.0 (published first).
- Wire revision 2; 0.16.x archives decode byte-identically.
- 18 tests, clippy clean, output byte-identical across 1t/6t and against the
  scalar core.
