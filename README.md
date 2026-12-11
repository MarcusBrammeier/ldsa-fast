<p align="center">
  <img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/hero.png" alt="ldsa-fast — AVX2/NEON SIMD FIR encoder and threaded reader for LDSA" width="100%">
</p>

<p align="center">
  <a href="https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/ci.yml"><img src="https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/fuzz.yml"><img src="https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/fuzz.yml/badge.svg" alt="Fuzz"></a>
  <a href="https://crates.io/crates/ldsa-fast"><img src="https://img.shields.io/crates/v/ldsa-fast.svg" alt="crates.io"></a>
  <a href="https://docs.rs/ldsa-fast"><img src="https://docs.rs/ldsa-fast/badge.svg" alt="docs.rs"></a>
  <a href="LICENSE-GPL-3.0"><img src="https://img.shields.io/badge/license-GPL--3.0--only-blue.svg" alt="License"></a>
  <img src="https://img.shields.io/badge/SIMD-AVX2%20%7C%20NEON-0ea5e9.svg" alt="SIMD AVX2 | NEON">
  <img src="https://img.shields.io/badge/MSRV-1.87-orange.svg" alt="MSRV 1.87">
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> ·
  <a href="#performance">Performance</a> ·
  <a href="#pipeline-architecture">Pipeline</a> ·
  <a href="#licensing">Licensing</a> ·
  <a href="https://github.com/MarcusBrammeier/ldsa">ldsa-core (MIT/Apache-2.0)</a>
</p>

---

**ldsa-fast** is the **AVX2 / NEON SIMD encoder and multi-threaded reader** for
[LDSA](https://github.com/MarcusBrammeier/ldsa) — **up to 3.08× faster than
WavPack `-h`** on 6 cores (`96.8 MB/s` encode · `140 MB/s` unpack · `1.71×`
faster even on 1 thread for decode), with output **bit-for-bit identical to the
zero-dependency `ldsa-core` (verified continuously by differential fuzzing).

| | Measured (`0.17.0` decode · 136 MB DSD64 track · 6c i5-9500; encode from 0.16.0 public set) |
|---|---|
| **Encode (6t / 1t)** | **96.76 MB/s** (2.12× vs WavPack 45.63) · 1t **20.20 MB/s** (1.46× vs 13.80) |
| **Unpack (6t / 1t)** | **140 MB/s** at 6t · **27.7 MB/s** at 1t (**1.71× / 3.08×** WavPack 5.8.1 on the same track) |
| **Audit (6t / 1t)** | **1.105 s** at 6t · **4.906 s** at 1t on the 136 MB track (−15.3% / −22.0% vs 0.16.1) |
| **Verified ingest (6t / 1t)** | **48.21 MB/s** matched-4 (2.13× vs 22.59; 10/10 pass at 48.10 vs WavPack 4/10) · 1t **9.87 MB/s** (1.36×) |
| **Determinism & RSS** | **Identical SHA-256** across scalar, 1t and Nt within a release · **<20 MB** peak RSS encode/audit/unpack |

---

## Quick start

```sh
cargo install ldsa-fast
```

Prebuilt binaries for Linux (`x86_64` gnu/musl, `aarch64`), macOS (`arm64`,
`x86_64`), and Windows (`x86_64`) with `SHA256SUMS` are attached to every
[GitHub Release](https://github.com/MarcusBrammeier/ldsa-fast/releases).

```sh
# Encode DSF → LDSA (6 threads) with full read-back byte verification before commit
ldsa-fast input.dsf output.ldsa --threads 6 --verify

# Parallel integrity audit (layout + per-frame CRC-32C + canonical SHA-256 HASH)
ldsa-fast audit output.ldsa --threads 6

# Parallel lossless restore to DSF or DSDIFF
ldsa-fast unpack output.ldsa back.dsf --threads 6
ldsa-fast unpack output.ldsa back.dff --threads 6 --dff

# Optional probability-fit stride (default 16 matches ldsa pack byte-for-byte)
ldsa-fast input.dsf output.ldsa --stride 4 --threads 6
```

*Input for encoding is `.dsf`; DSDIFF (`.dff`) encoding is handled by `ldsa pack`
in [`ldsa`](https://github.com/MarcusBrammeier/ldsa). `ldsa-fast audit` and
`ldsa-fast unpack` read all valid LDSA containers identically to the scalar
core.*

---

## Performance

**0.17.0 — decode is 20–23% faster (wire and encoder unchanged; 136 MB DSD64
track · i5-9500 6c/6t).** Two queued frames decode as four tag-2 chains, with
core's scaled LUT and 64-bit range refill:

| Operation | 0.16.1 | 0.17.0 | delta |
|---|---:|---:|---:|
| Unpack 1t | 6.343 s · 21.4 MB/s | 4.907 s · **27.7 MB/s** | −22.6% |
| Unpack 6t | 1.222 s · 111 MB/s | 0.972 s · **140 MB/s** | −20.5% (best 151) |
| Audit 1t / 6t | 6.293 / 1.305 s | 4.906 / 1.105 s | −22.0% / −15.3% |

WavPack 5.8.1 on the same track: `wvunpack --threads=1` 16.2 MB/s, default
multithreaded 45.4 MB/s — **1.71×** and **3.08×**. Density is 0.16.0's
(encoder byte-identical); the full 0.17.0 public/library sweeps are in progress.

**0.16.0 — 10-file public DSD64–DSD256 sweep (2.21 GB · i5-9500 6c/6t)**

| Operation | 6t LDSA | 6t WavPack | 6t speedup | 1t LDSA | 1t WavPack | 1t speedup |
|---|---:|---:|---:|---:|---:|---:|
| Encode | 96.76 MB/s | 45.63 MB/s | 2.12× | 20.20 MB/s | 13.80 MB/s | 1.46× |
| Verify (matched 4)* | 48.21 MB/s | 22.59 MB/s | 2.13× | 9.87 MB/s | 7.25 MB/s | 1.36× |
| Audit | 96.92 MB/s | 48.98 MB/s | 1.98× | 19.25 MB/s | 15.11 MB/s | 1.27× |
| Unpack | 105.79 MB/s | 49.84 MB/s | 2.12× | 19.36 MB/s | 15.25 MB/s | 1.27× |

\*WavPack `-v` aborts on 6 non-zero-padded DSF files (4/10 pass); `ldsa-fast`
0.16.0 verifies all 10/10 at 48.10 MB/s (6t). Density is **−3.60%** versus
0.15.0 on this set: **2.118× vs WavPack 2.096×**, i.e. 1.03% smaller than
WavPack `-h` (it was 2.67% larger). Speed is unchanged from 0.15.0.

<p align="center">
  <img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/throughput.png" alt="Throughput — ldsa-fast vs WavPack 5.8.1 -h on the 10-file public DSD64–DSD256 corpus (2.21 GB); 0.15.0 speeds, unchanged in 0.16.0" width="100%">
</p>

*Chart shows the 0.15.0 speeds and density; 0.16.0 changes size only, not speed.*

**0.14.1 — 58.0 GB / 183-file library baseline (0.16.0 samples in the core
repo: DSD64 −3.45%, DSD128 −1.99%)**

| Operation (0.14.1 · 58.0 GB / 183 files) | Threads | LDSA MB/s | WavPack MB/s | Speedup |
|---|---:|---:|---:|---:|
| Encode | 6 | 63.64 | 40.68 | 1.56× |
| Verify (encode + read-back) | 6 | 32.08 (183/183) | 21.12 (179/183) | 1.52× |
| Audit (decode + hash) | 6 | 64.80 | 46.75 | 1.39× |
| Unpack | 6 | 69.70 | 48.47 | 1.44× |
| Encode | 1 | 15.39 | 13.32 | 1.16× |

Full tables, caveats, and reproducible SHA-256 manifests live in the core
repository:
[`ldsa/docs/BENCHMARKS.md`](https://github.com/MarcusBrammeier/ldsa/blob/main/docs/BENCHMARKS.md)
([`docs/BENCHMARKS.md`](docs/BENCHMARKS.md)).

```sh
# Local single-file kernel benchmark
cargo run --release --features bench --bin ldsa-fast-bench -- input.dsf 65536 6
```

---

## Pipeline architecture

<p align="center">
  <img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/pipeline.png" alt="ldsa-fast SIMD Encode and Credit-Bounded Decode Pipeline" width="100%">
</p>

- **`fir` (x86-64 AVX2):** word-wise `pack_bits`, vectorized 64-tap LPC
  autocorrelation (`fit`), and fused prediction/range-coding (`pack_fused`) with
  safe runtime CPU dispatch.
- **`fir` (ARM64 NEON):** `pack_fused` computes the 64-tap dot product in 16
  `vmlal_s16` instructions instead of 64 scalar multiply-adds (baseline on
  aarch64, byte-identical to scalar; ARM64 hardware benchmarks are planned for
  1.0).
- **`container` (persistent encode pipeline):** spawns one worker pool for the
  entire file with a bounded job window, shares each frame's `Arc` payload
  between the encoder and canonical `HASH` thread (no deep clone), reorders
  completed frames through a `BTreeMap`, and writes strictly in frame order to
  `OUT.<pid>.<nanos>.tmp` before atomic rename. Preserves DSF ID3 tags;
  `encode_fir_streaming_controlled` exposes progress callbacks and `AtomicBool`
  cancellation.
- **`decode::pipeline`:** shared by `audit`, `unpack`, and `--verify`. Validates
  the file via `ldsa_core::stream::plan_file`, feeds N parallel decode workers
  (running `ldsa-core`'s two-channel lockstep FIR decoder) through a credit
  window, and drains frames in strict order through a `BTreeMap` collector.
  `--verify` decodes the written temp file, byte-compares every frame and
  attached tag against the source DSF, and checks `HASH` before atomic commit.

`cargo test --release` verifies cross-decode parity, 1t/6t/scalar byte equality,
zero-probability clamping, bounded progress/cancellation, and tagged verify
round-trips. Two `cargo-fuzz` targets (`differential` and `decode_differential`)
fuzz SIMD-vs-scalar parity continuously in CI.

<details>
<summary><strong>Diagnostic environment switches</strong> (kernel A/B measurement only)</summary>

Unset selects the fastest supported path for the host CPU; forced paths still
check CPU features and fall back safely rather than executing illegal
instructions. None of them change the output bytes.

| Variable | Values | Effect |
|---|---|---|
| `LDSA_LPC_SIMD` | `off`, `popcnt`, `avx2` | Force the LPC pair-count kernel |
| `LDSA_PRED_SIMD` | `off`, `scalar`, `branched`, `avx2` | Force the prediction loop (`branched` is the pre-2026 scalar baseline) |
| `LDSA_PRED_TILE` | `0` | Select the whole-plane path instead of the tiled path |

</details>

---

## Licensing

**GPL-3.0-only** ([`LICENSE-GPL-3.0`](LICENSE-GPL-3.0)), with a **commercial
licence** available for closed-source embedding — see
[`COMMERCIAL.md`](COMMERCIAL.md).

`ldsa-fast` is a speed product, not a format lock-in: it depends on `ldsa-core`
and never the reverse. Reading, verifying, or writing compliant LDSA files never
requires `ldsa-fast`, and a reader cannot tell whether a file was encoded by
`ldsa-fast` or the MIT/Apache-2.0 reference core.

- Core specification, vectors, and reference codec:
  <https://github.com/MarcusBrammeier/ldsa>
- Release notes: [`docs/RELEASE-NOTES-0.17.0.md`](docs/RELEASE-NOTES-0.17.0.md)
