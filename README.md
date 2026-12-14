<p align="center">
  <img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/hero.png" alt="ldsa-fast — AVX2/NEON SIMD FIR encoder and quad-chain threaded reader for LDSA" width="100%">
</p>

<p align="center">
  <a href="https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/ci.yml"><img src="https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/fuzz.yml"><img src="https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/fuzz.yml/badge.svg" alt="Fuzz"></a>
  <a href="https://crates.io/crates/ldsa-fast"><img src="https://img.shields.io/crates/v/ldsa-fast.svg" alt="crates.io"></a>
  <a href="https://docs.rs/ldsa-fast"><img src="https://docs.rs/ldsa-fast/badge.svg" alt="docs.rs"></a>
  <a href="LICENSE-GPL-3.0"><img src="https://img.shields.io/badge/license-GPL--3.0--only-blue.svg" alt="License"></a>
  <img src="https://img.shields.io/badge/SIMD-AVX2%20%7C%20NEON-9333ea.svg" alt="SIMD AVX2 | NEON">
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

**ldsa-fast** is the **AVX2 / NEON SIMD encoder and quad-chain multi-threaded
reader** for [LDSA](https://github.com/MarcusBrammeier/ldsa) (**DSD64–DSD1024**,
`.dsf`, `.dff`, and recursive library trees) — **2.43×–2.82× faster than WavPack
`-h`** across full-library and public sweeps (**137.01 MB/s** unpack /
**121.92 MB/s** audit on the 179-file library, **130.6 MB/s** on 6-channel
unpack, **140.0 MB/s / 3.08×** on DSD64 reference unpack), **1.58×–1.71×** faster
even on 1 core, with output **bit-for-bit identical to the zero-dependency
`ldsa-core`** (verified continuously by differential fuzzing).

| | Measured vs WavPack 5.8.1 `-h` (Intel i5-9500 6c/6t · Linux 7.0.14) |
|---|---|
| **Full 179-file library (56.36 GB · 0.18.0 re-measured 2026-12-14)** | **2.82× unpack** (`137.01` vs `48.51 MB/s`) · **2.61× audit** (`121.92` vs `46.69`) · **2.43× encode** (`98.72` vs `40.69`) · **2.46× verify** (`52.72`, `179/179`) · **−3.54% smaller** (`−8.47%` DSD64, `−6.24%` 6ch, `−0.91%` DSD128) |
| **10-file public DSD64–256 (2.21 GB)** | **2.56× unpack** (`125.88` vs `49.11 MB/s`) · **2.07× encode** (`94.45`) · **2.24× audit** (`109.23`) · **2.23× verify** (`51.40`, `10/10`) · **−1.03% smaller** (Studio `−1.63%`, Synthetic `+0.90%`) |
| **`0.18.0` decode & audit gains** | **Mini-25 (8.09 GB): 136.15 MB/s unpack (`+11.2%`), 124.81 audit (`+12.5%`), 53.54 verify** · **6ch unpack 130.6** · **6ch audit 121.0** · **stereo audit 123.6** |
| **Formats & batch** | Native `.dsf` and `.dff` magic detection (`DSD ` / `FRM8`) · recursive `ldsa-fast DIR OUTDIR` library mirroring · skips non-audio files cleanly |
| **Determinism & RSS** | **Identical SHA-256** across scalar, 1t, and Nt (`0.16` / `0.17` / `0.18` archive bytes unchanged, `0/25` Mini-25 diffs) · **<20 MB** peak RSS encode/audit/unpack |

---

## Quick start

```sh
cargo install ldsa-fast
```

Prebuilt binaries for Linux (`x86_64` gnu/musl, `aarch64`), macOS (`arm64`,
`x86_64`), and Windows (`x86_64`) with `SHA256SUMS` are attached to every
[GitHub Release](https://github.com/MarcusBrammeier/ldsa-fast/releases).

```sh
# Encode DSF or DSDIFF → LDSA (6 threads) with full read-back verification before commit
ldsa-fast input.dsf output.ldsa --threads 6 --verify
ldsa-fast input.dff output.ldsa --threads 6 --verify

# Encode an entire library recursively (.dsf + .dff), mirroring paths into OUTDIR
ldsa-fast ~/Music/DSD ~/Music/DSD-ldsa --threads 6 --verify

# Parallel canonical integrity audit (layout + every frame CRC-32C + canonical SHA-256 HASH)
ldsa-fast audit output.ldsa --threads 6

# Parallel lossless restore to DSF or DSDIFF
ldsa-fast unpack output.ldsa back.dsf --threads 6
ldsa-fast unpack output.ldsa back.dff --threads 6 --dff

# Optional probability-fit stride (default 16 matches ldsa pack byte-for-byte)
ldsa-fast input.dsf output.ldsa --stride 4 --threads 6
```

*Encoding sniffs source magic (`DSD ` or `FRM8`) for both DSF and DSDIFF; the
container records the source bit order so a `.dff` archive audits to the exact
same canonical SHA-256 as its `.dsf` twin. Directory input is encode-only: it
recurses over `.dsf`/`.dff`, ignores artwork/logs/cue files, mirrors relative
paths, and prints one line per file plus a summary (exiting 1 if any file
fails). `ldsa-fast audit` and `ldsa-fast unpack` operate on one archive at a
time and match the scalar core identically.*

---

## Performance

### What's new in `0.18.0` (A/B + Mini-25 on i5-9500 6c/6t)

- **DSDIFF input & recursive batch mode** (`ldsa-fast DIR OUTDIR`).
- **Four-chain multichannel decode** inherited from `ldsa-core 0.18.0` (`4ch`
  whole, `6ch` 4+2, `8ch` 4+4) + `DsfWriter` DFF→DSF fix.
- **Canonical MSB-first `audit`** via `pipeline(..., canonical=true)` +
  `AudioHasher::new_canonical`, removing the redundant DSF bit-reversal pass.

| Operation (`0.17.0` → `0.18.0`) | `0.17.0` | `0.18.0` | **Delta** |
|---|---:|---:|---:|
| **Mini-25 Unpack (6t · 8.09 GB)** | 122.42 MB/s | **136.15 MB/s** | **+11.2%** |
| **Mini-25 Audit (6t · 8.09 GB)** | 110.95 MB/s | **124.81 MB/s** | **+12.5%** |
| **Mini-25 Verify (6t · 8.09 GB)** | 51.46 MB/s | **53.54 MB/s** | **+4.0%** |
| **Unpack 6ch (6t / 1t)** | 114.2 / 21.6 MB/s | **130.6 / 24.2 MB/s** | **+14.4% / +12.2%** |
| **Audit 6ch (6t)** | 105.4 MB/s | **121.0 MB/s** | **+14.8%** |
| **Audit stereo (6t / 1t)** | 109.4 / 23.3 MB/s | **123.6 / 26.3 MB/s** | **+13.1% / +12.7%** |

*(Reference DSD64 stereo unpack: **140.0 MB/s** at 6t, peak 151 MB/s, **3.08×**
WavPack 45.4 MB/s; **27.7 MB/s** at 1t, **1.71×** WavPack 16.2 MB/s.)*

<p align="center">
  <img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/throughput.png" alt="Throughput — ldsa-fast 0.18.0 vs WavPack 5.8.1 -h (green = LDSA faster, gray = WavPack baseline)" width="100%">
</p>

### Full 179-file library sweep (56.36 GB · DSD64 & DSD128 · 179/179 exit 0)

| Operation (56.36 GB · 179 files · 0.18.0 re-measured 2026-12-14) | Threads | LDSA | WavPack `-h` | **Speedup** |
|---|---:|---:|---:|---:|
| **Encode** | 1 | **20.98 MB/s** | 13.31 MB/s | **1.58×** |
| **Encode** | 6 | **98.72 MB/s** | 40.69 MB/s | **2.43×** |
| **Verify** (encode + read-back)\* | 6 | **52.72 MB/s** (`179/179`) | 21.45 MB/s (`175/179`) | **2.46×** |
| **Audit** (decode + hash) | 6 | **121.92 MB/s** | 46.69 MB/s | **2.61×** |
| **Unpack** | 6 | **137.01 MB/s** | 48.51 MB/s | **2.82×** |

Whole-library density: **−3.54% smaller** (`1.8887×` vs `1.8219×`, ~1.10 GB
saved; **DSD64 −8.47%**, **Six-channel −6.24%**, **DSD128 −0.91%**). Encoder
output is byte-identical in `0.18.0` (`0/25` size mismatches on Mini-25).

### Reproducible 10-file public DSD64–DSD256 sweep (2.21 GB)

| Operation (10-file public) | 6t LDSA | 6t WavPack | **6t speedup** | 1t LDSA | 1t WavPack | **1t speedup** |
|---|---:|---:|---:|---:|---:|---:|
| **Encode** | **94.45 MB/s** | 45.70 MB/s | **2.07×** | **20.22 MB/s** | 13.82 MB/s | **1.46×** |
| **Verify (matched 4)\*** | **51.40 MB/s** | 23.10 MB/s | **2.23×** | **10.81 MB/s** | 7.24 MB/s | **1.49×** |
| **Audit** | **109.23 MB/s** | 48.83 MB/s | **2.24×** | **23.35 MB/s** | 15.13 MB/s | **1.54×** |
| **Unpack** | **125.88 MB/s** | 49.11 MB/s | **2.56×** | **23.47 MB/s** | 15.26 MB/s | **1.54×** |

\*WavPack `-v` aborts on 6 non-zero-padded DSF files (`4/10` pass); `ldsa-fast`
verifies all `10/10` at **51.40 MB/s** (6t). Density: **−1.03% smaller**
overall (`2.1176×` vs `2.0959×`; **Studio DSD256 −1.63%**, **Synthetic
PCM→DSD `+0.90%`**).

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
  <img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/pipeline.png" alt="ldsa-fast 0.18.0 DSF/DFF Batch SIMD Encode and 4-Chain Quad Decode Pipeline" width="100%">
</p>

- **`fir` (x86-64 AVX2):** word-wise `pack_bits`, vectorized 64-tap LPC
  autocorrelation (`fit` with `1e-6` conditioning and nearest-step `probs`
  rounding), and fused prediction/range-coding (`pack_fused`) with safe runtime
  CPU dispatch.
- **`fir` (ARM64 NEON):** `pack_fused` computes the 64-tap dot product in 16
  `vmlal_s16` instructions instead of 64 scalar multiply-adds (baseline on
  aarch64, byte-identical to scalar; ARM64 hardware benchmarks are planned for
  1.0).
- **`container` (persistent encode pipeline + DSF/DSDIFF/batch):** detects
  `.dsf` (`DSD `) or `.dff` (`FRM8`, zero-copy `DffStream`) by magic, spawns one
  persistent worker pool with a bounded job window, shares each frame's `Arc`
  payload between the encoder and canonical `HASH` thread (zero deep clone),
  drains completed frames strictly in order through a `BTreeMap`, and writes
  atomically via `OUT.<pid>.<nanos>.tmp`. Preserves DSF ID3 tags and skips tag
  comparison on tagless DSDIFF sources.
- **`decode::pipeline` (4-chain quad + canonical audit):** shared by `audit`,
  `unpack`, and `--verify`. Validates the file via `ldsa_core::stream::plan_file`,
  dispatches N workers through a credit window — pairing two queued stereo
  frames into four lockstep chains (`decode_frame_image_pair_into`) and running
  4/6/8-channel frames through `ldsa-core`'s four-chain quad decoder — and
  drains strictly in order. `audit` requests canonical MSB-first bytes directly
  (`AudioHasher::new_canonical`), eliminating redundant bit reversal.

`cargo test --release --locked` runs **19 tests** verifying DFF/DSF encode &
verify parity, 1t/6t/scalar byte equality, zero-probability clamping, bounded
progress/cancellation, and tagged verify round-trips. Two `cargo-fuzz` targets
(`differential` and `decode_differential`, now inheriting `ldsa-core` from the
workspace) fuzz SIMD-vs-scalar parity continuously in CI.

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
licence** available for closed-source embedding (and enterprise hardware
SHA-NI / ARMv8 SHA2 acceleration) — see [`COMMERCIAL.md`](COMMERCIAL.md).

`ldsa-fast` is a speed product, not a format lock-in: it depends on `ldsa-core`
and never the reverse. Reading, verifying, or writing compliant LDSA files never
requires `ldsa-fast`, and a reader cannot tell whether a file was encoded by
`ldsa-fast` or the MIT/Apache-2.0 reference core.

- Core specification, vectors, and reference codec:
  <https://github.com/MarcusBrammeier/ldsa>
- Release notes: [`docs/RELEASE-NOTES-0.18.0.md`](docs/RELEASE-NOTES-0.18.0.md)
- Previous: [`docs/RELEASE-NOTES-0.17.0.md`](docs/RELEASE-NOTES-0.17.0.md)