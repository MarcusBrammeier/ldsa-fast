# ldsa-fast 0.16.0 — release notes

Density release. Requires `ldsa-core` **0.16.0**; wire revision 2, the decoder
and every speed row are unchanged. Archives written by 0.16.0 are smaller
because the LPC fit no longer carries the 1e-3 diagonal loading, and `p11 / 8`
is rounded instead of truncated.

`ldsa-fast` and `ldsa-core` remain byte-identical: the same weights, the same
model bytes, the same archive. Verified by encoding a DSD64 source with both
and comparing the files.

## Density

End-to-end encode, 6 threads, WavPack 5.8.1 `-h` on the same host.

| Corpus | Source | 0.15.0 → 0.16.0 | LDSA smaller than WavPack |
|---|---:|---:|---:|
| 10-file public set (DSD64–DSD256) | 2.21 GB | **−3.60%** | **1.03%** (was 2.67% bigger) |
| DSD64 library sample (16 files) | 1.68 GB | **−3.45%** | **8.9%** (was 5.7%) |
| DSD128 library sample (16 files) | 3.27 GB | **−1.99%** | **1.0%** (was 1.0% bigger) |
| 25-file stress sample (incl. 2× 6ch) | 8.09 GB | **−4.16%** | **6.7%** (was 2.7%) |

All seven studio DSD256 public files move from 0.96–4.22% behind WavPack to
0.15–2.68% ahead (Sound Liaison Pure DSD256: 4.10% behind → 1.79% ahead). The
worst quiet DSD64 track improves 8.34%. Quiet DSD128 remains the one
losing pocket (−1.7 to −2.0% per file on the stress sample; the worst is still
9.2% behind WavPack).

## Speed

Unchanged: 6t encode 3.03 s vs 3.13 s and 1t 14.80 vs 14.90 s on a 136 MB DSD64
file (553–566% CPU at 6t). Decode is untouched; 0.15.0 archives still audit and
unpack byte-identically.

## Tests

18 tests pass; clippy clean. `ldsa-core` 0.16.0 adds pathological-stream tests
(silence, `FF`, `55`, `AA`, `33`, `0F`, `03`, PRBS) through fit, pack and unpack.

## Not in this release

The full 183-file re-run, the `bin_scale` multiplier trial, and any Wire Rev 3
work. See `ldsa/docs/IDEAS.md`.
