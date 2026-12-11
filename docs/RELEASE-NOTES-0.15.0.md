# ldsa-fast 0.15.0 — release notes

Minor release. Requires `ldsa-core` **0.15.0**; encoder output and container
wire are unchanged. The bytes written are **bit-for-bit identical to 0.14.1**
(verified on every file of the public corpus), and a reader cannot tell which
crate produced an archive.

## Speed

Reference host: Intel Core i5-9500 (6c/6t), 64 KiB frames, page-cache warmed,
WavPack 5.8.1 `-h`, exactly the same thread count for both tools. Fresh
end-to-end run of the 10-file public corpus (2.21 GB, DSD64–DSD256).

| operation | 6t ldsa-fast | 6t WavPack | 6t speedup | 1t ldsa-fast | 1t WavPack | 1t speedup |
|---|---:|---:|---:|---:|---:|---:|
| encode | **96.76 MB/s** | 45.63 | 2.12× | **20.20** | 13.80 | 1.46× |
| verify (matched 4) | **48.21** | 22.59 | 2.13× | **9.87** | 7.25 | 1.36× |
| audit (decode + hash) | **96.92** | 48.98 | 1.98× | **19.25** | 15.11 | 1.27× |
| unpack | **105.79** | 49.84 | 2.12× | **19.36** | 15.25 | 1.27× |

`ldsa-fast` verifies 10/10 files at 48.10 MB/s (6t); WavPack `-v` aborts on six
non-zero-padded DSF files (4/10). Peak RSS stays below 20 MB.

Against 0.14.1 on the same host: six-thread encode +21–45% depending on rate and
channel count; single-thread decode +51–56% (the lockstep decoder is in
`ldsa-core`, so the CLI, players and `ldsa-fast` all get it).

## Changes

- **Persistent streaming encode pipeline.** `encode_fir_streaming_controlled`
  no longer reads a batch, deep-copies every payload for the `HASH` thread,
  spawns a fresh `thread::scope`, joins it and only then writes. It now runs one
  worker pool for the entire file with a bounded job window, an ordered
  `BTreeMap` writer, and an `Arc`-shared payload between the encoder and the
  hasher. Frame order, byte order, progress callbacks and cancellation are
  unchanged. Six-thread encode now saturates the cores (483% → 569–588% CPU).
- **Decoder speed inherited from `ldsa-core` 0.15.0.** The permissive core now
  decodes adjacent FIR channels in one lockstep loop; `ldsa-fast`'s
  `audit`/`unpack`/`--verify` call that decoder, so no duplicated framing code
  and no new seam. Single-thread decode moves from 12.7 to ~19.4 MB/s.
- **Word-wise `pack_bits`** and **DFF zero-copy** in the encoder path.
- **Tests.** The pairing rule is pinned by eight new tests in `ldsa-core`
  (mono, 3ch, 5ch, mixed-tag frames, both bit orders).

## Notes

- `probs` rounding and any Wire Rev 3 work are **not** in this release; output
  bytes stay identical to 0.14.1.
- Full 183-file library tables are in the core repository
  (`ldsa/docs/BENCHMARKS.md`); the 0.15.0 full throughput re-run will replace
  the labelled 0.14.1 baseline when it completes.
