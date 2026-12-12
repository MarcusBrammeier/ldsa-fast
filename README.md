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
WavPack `-h`** on 6 cores (`94.5 MB/s` encode · `125.9 MB/s` unpack on the
public set, `140 MB/s` peak), **1.71×** faster even on 1 thread for decode, with
output **bit-for-bit identical to the zero-dependency `ldsa-core`** (verified
continuously by differential fuzzing).

| | Measured (`0.17.0` · 10-file public DSD64–DSD256 corpus · 2.21 GB · 6c i5-9500) |
|---|---|
| **Encode (6t / 1t)** | **94.45 MB/s** (2.07× vs WavPack 45.70) · 1t **20.22 MB/s** (1.46× vs 13.82) |
| **Unpack (6t / 1t)** | **125.88 MB/s** at 6t · **23.47 MB/s** at 1t (**2.56× / 1.54×** WavPack 5.8.1) |
| **Audit (6t / 1t)** | **109.23 MB/s** at 6t · **23.35 MB/s** at 1t (**2.24× / 1.54×**) |
| **Verified ingest (6t / 1t)** | **51.40 MB/s** matched-4 (2.23× vs 23.10; 10/10 pass vs WavPack 4/10) · 1t **10.81 MB/s** (1.49×) |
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
# Encode DSF or DSDIFF → LDSA (6 threads) with full read-back byte verification before commit
ldsa-fast input.dsf output.ldsa --threads 6 --verify
ldsa-fast input.dff output.ldsa --threads 6 --verify

# Parallel integrity audit (layout + per frame CRC-32C + canonical SHA-256 HASH)
ldsa-fast audit output.ldsa --threads 6

# Parallel lossless restore to DSF or DSDIFF
ldsa-fast unpack output.ldsa back.dsf --threads 6
ldsa-fast unpack output.ldsa back.dff --threads 6 --dff

# Whole library: every .dsf/.dff under DIR, mirrored into OUTDIR
ldsa-fast ~/Music/DSD ~/Music/DSD-ldsa --threads 6 --verify

# Optional probability-fit stride (default 16 matches ldsa pack byte-for-byte)
ldsa-fast input.dsf output.ldsa --stride 4 --threads 6
```

*Encoding accepts both DSF and DSDIFF; the container records the source bit
order, so a `.dff` archive audits to the same canonical SHA-256 as its `.dsf`
twin. A directory input encodes recursively, keeps the relative paths, and
prints one line per file plus a total summary. `ldsa-fast audit` and `ldsa-fast unpack` read all
valid LDSA containers identically to the scalar core.*

---

## Performance

**0.18.0 — DSDIFF input, recursive batch mode, and a faster audit.** `.dff`
sources encode natively, `ldsa-fast DIR OUTDIR` mirrors a library tree, and
`audit` hashes canonical MSB-first bytes without reversing every byte back.
Inherits the core's four-chain 4/6/8-channel decode and the DSF-writer fix.
Measured on the reference host: 6ch unpack **114 → 131 MB/s** (6t), 6ch audit
**105 → 121 MB/s**, stereo audit **109 → 124 MB/s**; encoder output is
byte-identical.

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

**0.17.0 — 10-file public DSD64–DSD256 sweep (2.21 GB · i5-9500 6c/6t)**

| Operation | 6t LDSA | 6t WavPack | 6t speedup | 1t LDSA | 1t WavPack | 1t speedup |
|---|---:|---:|---:|---:|---:|---:|
| Encode | 94.45 MB/s | 45.70 MB/s | 2.07× | 20.22 MB/s | 13.82 MB/s | 1.46× |
| Verify (matched 4)* | 51.40 MB/s | 23.10 MB/s | 2.23× | 10.81 MB/s | 7.24 MB/s | 1.49× |
| Audit | 109.23 MB/s | 48.83 MB/s | 2.24× | 23.35 MB/s | 15.13 MB/s | 1.54× |
| Unpack | 125.88 MB/s | 49.11 MB/s | 2.56× | 23.47 MB/s | 15.26 MB/s | 1.54× |

\*WavPack `-v` aborts on 6 non-zero-padded DSF files (4/10 pass); `ldsa-fast`
0.17.0 verifies all 10/10 at 51.40 MB/s (6t). Density is unchanged from 0.16.0:
**2.1176× vs WavPack 2.0959×**, i.e. 1.03% smaller than WavPack `-h`.

<p align="center">
  <img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/throughput.png" alt="Throughput — ldsa-fast 0.17.0 vs WavPack 5.8.1 -h on the 10-file public DSD64–DSD256 corpus (2.21 GB)" width="100%">
</p>

*Chart is 0.17.0 artwork; the tables above are authoritative.*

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
- Release notes: [`docs/RELEASE-NOTES-0.18.0.md`](docs/RELEASE-NOTES-0.18.0.md)
- Previous: [`docs/RELEASE-NOTES-0.17.0.md`](docs/RELEASE-NOTES-0.17.0.md)
