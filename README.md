# ldsa-fast

[![ci](https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/ci.yml/badge.svg)](https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/ldsa-fast.svg)](https://crates.io/crates/ldsa-fast)
[![docs.rs](https://docs.rs/ldsa-fast/badge.svg)](https://docs.rs/ldsa-fast)
[![license](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE-GPL-3.0)

<img src="https://raw.githubusercontent.com/MarcusBrammeier/ldsa-fast/main/docs/assets/hero.png" alt="ldsa-fast — accelerated LDSA engine" width="100%">

**The speed layer for LDSA.** AVX2/NEON FIR encoding and a threaded
`audit`/`unpack` reader. Output is byte-identical to the scalar core; the bytes
are defined by [`ldsa-core`](https://github.com/MarcusBrammeier/ldsa), not here.

Measured on 183 real DSD files (57,945 MB, 6-core i5-9500), 6 threads:

| operation | throughput | vs WavPack `-h` |
|---|---:|---:|
| Encode | 63.6 MB/s | **1.56×** |
| Verify (encode + read-back) | 32.1 MB/s | **1.52×*** |
| Audit (decode + hash) | 64.8 MB/s | 1.39× |
| Unpack | 69.7 MB/s | 1.44× |

\* WavPack verify covers 179 of 183 files; the four with non-zero DSF tail
padding abort. Peak RSS is below 20 MB for encode/audit/unpack and 40.9 MB for
verify. Full method and the public 10-file matrix:
[`ldsa/docs/BENCHMARKS.md`](https://github.com/MarcusBrammeier/ldsa/blob/main/docs/BENCHMARKS.md).

Input is a `.dsf` file. DSDIFF (`.dff`) input is handled by `ldsa pack` in the
core repository; this encoder does not parse DSDIFF.

## Quick start

```sh
cargo install ldsa-fast

ldsa-fast input.dsf output.ldsa --threads 6 --verify
ldsa-fast audit  input.ldsa --threads 6
ldsa-fast unpack input.ldsa back.dsf --threads 6
ldsa-fast unpack input.ldsa back.dff --dff --threads 6
```

Build from a checkout:

```sh
cargo build --release
cargo test --release
./target/release/ldsa-fast input.dsf output.ldsa --threads 6 --verify
```

## How it works

- `fir` — AVX2 `fit`/`pack_fused` on x86-64.
- `fir` on aarch64 — NEON `pack_fused`: the 64-tap dot is 16 `vmlal_s16`
  instead of 64 scalar multiply-adds. NEON is baseline on ARM64, so there is no
  runtime dispatch. The bytes are identical to the scalar coder. This x86
  benchmark host cannot execute the NEON path, so no NEON speed is quoted here;
  measure it on real ARM64 hardware before quoting it.
- `container::encode_fir` — full `.ldsa` bytes in memory. One thread delegates
  to the core writer with the accelerated callback; six threads encode whole
  frames in parallel and assemble the same superblock and index.
- `ldsa-fast` — streaming CLI. It binds at most one batch of frames in memory
  (`batch_cap`, max 64), writes to `OUT.<pid>.<nanos>.tmp`, and atomically
  renames on success. It attaches the canonical `HASH` chunk and any DSF tag.
- `encode_fir_streaming_controlled` — the library path with an `EncodeProgress`
  callback and `AtomicBool` cancellation. Use this rather than raw thread
  control.

`--stride N` samples every Nth bit when fitting the 16 probabilities. The
default is **16**, which matches `ldsa pack` and keeps the output byte-identical.
Another stride is byte-identical to the core *at that stride* and nothing else;
it trades fit time for density, not wire format.

`--verify` decodes the temp file through the shared credit-bounded
`decode::pipeline` before the rename, at the same `--threads` count as the
encode. Workers decode in parallel; an ordered `BTreeMap` collector feeds the
verifier one frame at a time, and the reader's credit window bounds memory. The
output is never replaced by an unverified file.

`ldsa-fast audit` and `ldsa-fast unpack` use the same strict preamble
(`ldsa_core::stream::plan_file`) and frame decoder as the reference CLI, so they
accept and reject exactly the same files; the only difference is `--threads`.
The core remains the complete decoder; this crate is an optional speed-up.

Tests run cross-decode parity, 1t/6t container equality, byte-equality against
the scalar core, and a streaming round-trip with bounded progress and
cancellation.

<details>
<summary>Diagnostic environment switches</summary>

These exist to A/B the kernels on a given CPU, not as tuning knobs. Unset means
“pick the best path this CPU reports”; every forced path still checks the CPU
and falls back rather than executing an illegal instruction.

| variable | values | effect |
|---|---|---|
| `LDSA_LPC_SIMD` | `off`, `popcnt`, `avx2` | force the LPC pair-count kernel |
| `LDSA_PRED_SIMD` | `off`, `scalar`, `branched`, `avx2` | force the prediction loop; `branched` is the pre-2026 scalar baseline kept for measurement |
| `LDSA_PRED_TILE` | `0` | select the whole-plane path instead of the tiled one |

None of them change the bytes written — only the time to write them.

</details>

## Licensing

**GPL-3.0-only**, with a commercial licence for closed-source embedding — see
[`COMMERCIAL.md`](COMMERCIAL.md). The commercial licence buys the right to link
this crate into a closed-source product without applying the GPL to that product.
It is not required to read, write, benchmark or redistribute LDSA files, and it
does not change the encoded bytes. The permissive core remains a complete
decoder; nothing GPL is required to read an LDSA file.

Release notes: [`docs/RELEASE-NOTES-0.14.1.md`](docs/RELEASE-NOTES-0.14.1.md).
