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
[LDSA](https://github.com/MarcusBrammeier/ldsa) — **1.56× faster than WavPack
`-h`** on 6 cores (`63.6 MB/s` encode · `69.7 MB/s` unpack · `<20 MB` RSS for
encode/audit/unpack), with output **bit-for-bit identical** to the
zero-dependency `ldsa-core` (verified continuously by differential fuzzing).

| | Measured (`0.14.1` · 58.0 GB / 183 real DSD files · 6c i5-9500) |
|---|---|
| **Encode (6t)** | **63.6 MB/s** (`15.2 min`) — **1.56× faster** than WavPack `5.8.1 -h` (`40.7 MB/s`) |
| **Verified ingest (6t)** | **32.1 MB/s** (`183/183` pass) — **1.52× faster** than `wavpack -h -m -v` (`179/183`) |
| **Audit / Unpack (6t)** | **64.8 MB/s** audit (**1.39×**, `580%` CPU) · **69.7 MB/s** unpack (**1.44×**, `587%` CPU) |
| **Determinism & RSS** | **Identical SHA-256** across scalar, 1t, and N threads · **15.1–19.5 MB** peak RSS (`40.9 MB` verify) |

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

<p align="center">
  <img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/throughput.png" alt="Throughput — ldsa-fast 0.14.1 vs WavPack 5.8.1 -h on 58.0 GB real DSD library" width="100%">
</p>

Full 183-file (58.0 GB) and reproducible 10-file public DSD64–DSD256 benchmark
tables, 1-thread numbers, and caveats live in the core repository:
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

- **`fir` (x86-64 AVX2):** vectorized 64-tap LPC autocorrelation (`fit`) and
  fused prediction/range-coding (`pack_fused`) with safe runtime CPU dispatch.
- **`fir` (ARM64 NEON):** `pack_fused` computes the 64-tap dot product in 16
  `vmlal_s16` instructions instead of 64 scalar multiply-adds (baseline on
  aarch64, byte-identical to scalar; ARM64 hardware benchmarks are planned for
  1.0).
- **`container`:** streaming encoder bounded to at most one batch of frames
  (`batch_cap <= 64`), writing to `OUT.<pid>.<nanos>.tmp` and renaming
  atomically on success. Embeds canonical `HASH` and preserves DSF ID3 tags.
  Use `encode_fir_streaming_controlled` for library callers needing progress
  callbacks and `AtomicBool` cancellation.
- **`decode::pipeline`:** shared by `audit`, `unpack`, and `--verify`. Validates
  the file via `ldsa_core::stream::plan_file`, feeds N parallel decode workers
  through a credit window, and drains frames in strict order through a
  `BTreeMap` collector — eliminating head-of-line worker stalls while keeping
  RSS bounded. `--verify` decodes the written temp file, byte-compares every
  frame and attached tag against the source DSF, and checks `HASH` before
  atomic commit.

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
- Release notes: [`docs/RELEASE-NOTES-0.14.1.md`](docs/RELEASE-NOTES-0.14.1.md)
