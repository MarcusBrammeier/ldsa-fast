# ldsa-fast benchmarks — 0.9.x–0.13.x

Measured 2026-12-07/08 against release-mode binaries of the 0.9.0 codec
(2026-12-07 15:50); the codec is unchanged in 0.9.1. Host: six-core Intel Core
i5-9500 @ 3.00 GHz, 10 GiB RAM, Linux. Corpus: 184 DSF files scanned, **183
valid** — 13.98 h of DSD, 57,945 MB uncompressed. One truncated source is
rejected in every configuration; the tables count the 183 valid tracks.

0.10.x–0.13.x change the container reader, verification and the temp-file/CLI
plumbing, not the encoder kernel; this is the last full-corpus sweep and it
still describes the encoder. A 0.10.0 parity/throughput check on a 16.78 MB fixture is in the
v0.10.0 independent audit report.

## Method

- **Warm.** Each file is read once, whole, through a 4 MiB buffer immediately
  before its timed encode. The timed read then hits the page cache, so
  throughput measures the codec, not cold storage I/O. Warming is per file,
  never corpus-wide: the corpus is 55 GiB and the host has 10 GiB of RAM.
  `sync()` runs after the child is reaped and is never inside the timed window.
- **Throughput** = uncompressed source bytes / summed encode wall time
  (MB = 10^6 bytes). Per-stratum MB/s is the ratio of the column totals, not a
  mean of per-file rates.
- **Wall** is the child's wall time from `wait4` (spawn cost included); **CPU%**
  is `(user + sys) / wall`.
- 64 KiB frames (the default), one file at a time.
- `ldsa-fast --threads 1` and `ldsa-fast --threads 6`, default `--stride 16`.
- WavPack: `/usr/bin/wavpack`, **5.8.1**, with `-h -y -q -o <out>`; the
  one-thread column adds `--threads=1`, the multi-thread column uses WavPack's
  default threading.
- **Tier 1** is pack → unpack → byte compare. The table reports the encode pass
  and the unpack+compare pass separately; the end-to-end wall time is their sum
  (about 1,777 s for 6t), not either row alone. **Tier 2** is encode only, then
  compared byte-for-byte against the tier-1 container.

## Aggregate — 183 valid tracks

| config | tracks | ratio | throughput | wall s | CPU% | peak RSS |
|---|---:|---:|---:|---:|---:|---:|
| scalar `ldsa` 1t | 183 | 1.852× | 5.03 MB/s | 11,526 | 100% | 8 MB |
| `ldsa-fast` 1t | 183 | 1.852× | 15.51 MB/s | 3,737 | 108% | 10 MB |
| `ldsa-fast` 6t | 183 | 1.852× | 65.62 MB/s | 883 | 496% | 20 MB |
| WavPack `-h` 1t | 183 | 1.828× | 13.28 MB/s | 4,365 | 100% | 15 MB |
| WavPack `-h` mt | 183 | 1.827× | 36.79 MB/s | 1,575 | 322% | 17 MB |
| tier 1 unpack + compare, 6t | 183 | 1.852× | 64.82 MB/s decode | 894 | 493% | 20 MB |

<small>† 184 files were scanned; the 184th is truncated and is safely rejected in every configuration — 183 is the valid count, not a dropped row. The scalar row is the `ldsa-core` reference; the `ldsa-fast` rows are this crate.</small>

Real-time reference: stereo DSD64 is 0.706 MB/s of payload. At 65.62 MB/s the
six-thread encoder runs a DSD64 stereo stream at 92.9× real time (22.0× at one
thread; the scalar core runs 7.1×).

## By rate

| subset | tracks | ratio | `ldsa-fast` 1t / 6t MB/s | WavPack 1t / mt MB/s |
|---|---:|---:|---:|---:|
| DSD128/stereo | 95 | 1.746× | 15.11 / 64.45 | 13.11 / 36.81 |
| DSD64/6ch | 9 | 2.044× | 15.98 / 64.10 | 13.34 / 35.78 |
| DSD64/stereo | 79 | 2.075× | 16.32 / 69.16 | 13.66 / 37.14 |

The ratio is the same as the scalar core on every stratum; the accelerated
encoder is a speed product, not a different codec.

## Speed and CPU

- `ldsa-fast` is 3.1× the scalar `ldsa pack` row at one thread (15.51 vs
  5.03 MB/s), but that row includes `pack`'s frame verification. Against the
  unverified scalar encoder it is 1.73× (15.51 vs 9.46 MB/s, measured on the
  v0.10.0 audit fixture). At six threads it is 13.0× the scalar row.
- Against WavPack: 1.17× at one thread (15.51 vs 13.28 MB/s) and 1.78× on six
  (65.62 vs 36.79 MB/s).
- The one-thread row reports **108% CPU** because `ldsa-fast` keeps a separate
  hash/writer helper thread alive alongside the encoder even at `--threads 1`
  (`src/container.rs`); it is not a two-encoder run. In CPU-seconds it still
  beats WavPack 1t on every stratum: ~26.8 vs 28.5 (DSD128 stereo), ~42.7 vs
  48.0 (DSD64 6ch), ~12.7 vs 14.1 (DSD64 stereo).

## Integrity

- Every tier-2 encode is compared byte-for-byte with the tier-1 container:
  `ok_equal` on all 183 valid tracks at every configuration. `ldsa-fast` output
  is byte-identical to the scalar core, so all LDSA rows share one ratio.
- Tier 1 finishes 179 `ok` + 4 `padding_normalized`, plus the rejected source.
  The four are not failures: DSF pads each channel's final block to 4,096 B
  with zeros, while the LDSA container stores only `total_bits_per_channel` and
  cannot carry the unused tail. The writer emits the specification's zero
  padding, so a source that fills that tail with non-zero junk unpacks with
  identical audio and different padding bytes.

## Not measured here

- Decode-only throughput is the tier-1 unpack+compare row; it is a 6-thread
  measurement, not a separate 1-thread sweep. The accelerated crate ships an
  encoder only, so the decoder is the scalar core.
- Hardware DAC playback (the host has no audio device).
