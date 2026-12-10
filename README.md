# ldsa-fast

[![ci](https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/ci.yml/badge.svg)](https://github.com/MarcusBrammeier/ldsa-fast/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/ldsa-fast.svg)](https://crates.io/crates/ldsa-fast)
[![docs.rs](https://docs.rs/ldsa-fast/badge.svg)](https://docs.rs/ldsa-fast)
[![license](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE-GPL-3.0)

Accelerated FIR encoder and threaded `audit`/`unpack` for the LDSA container.

**Licence: GPL-3.0-only**, with a commercial licence available for closed-source
embedding — see `COMMERCIAL.md`. It depends on
`ldsa-core` and never the reverse; the wire format has one implementation and it
lives in the permissive core.

> This repository starts at 0.13.0. History, tags and release artifacts for
> 0.11.x–0.12.x are preserved in the archived
> [`MarcusBrammeier/ldsa-fast-legacy`](https://github.com/MarcusBrammeier/ldsa-fast-legacy).

Source: <https://github.com/MarcusBrammeier/ldsa-fast>
Core format and reference decoder:
<https://github.com/MarcusBrammeier/ldsa>

Input is a `.dsf` file. DSDIFF (`.dff`) input is handled by `ldsa pack` in the
core repository; this encoder does not parse DSDIFF.

```sh
cargo install ldsa-fast
```

A commercial licence is for linking this crate into a closed-source product
without placing that product under the GPL; it buys speed and the right to link,
nothing else. It is not required to read, write, benchmark or redistribute
LDSA files, and it does not make the output smaller — the bytes are identical to
the scalar encoder by design.

The encoder is a speed product, not a density fence: it fits the model with the
core's own sampled default (`probs_stride` 16) and assembles every frame through
`ldsa_core::format::frame_image`, so its output is **byte-identical** to the
scalar encoder. A reader cannot tell which produced a file.

```sh
cargo build --release
./target/release/ldsa-fast input.dsf output.ldsa --threads 6 --verify
./target/release/ldsa-fast input.dsf output.ldsa --stride 4
./target/release/ldsa-fast audit  input.ldsa --threads 6
./target/release/ldsa-fast unpack input.ldsa back.dsf --threads 6 [--dff]
cargo run --release --features bench --bin ldsa-fast-bench -- input.dsf 65536 6
```

`ldsa-fast audit` and `ldsa-fast unpack` are the threaded readers. They use the
same strict preamble (`ldsa_core::stream::plan_file`) and the same frame decoder
as the reference CLI, so they accept and reject exactly the same files; the only
difference is `--threads`. On four DSD64 tracks (637 MB) the decode pass runs at
12.7 MB/s with one worker and 62–69 MB/s with six.

`--stride N` samples every Nth bit when fitting the 16 probabilities; the
default is **16**, which is the core's default and the setting that makes the
output byte-identical to `ldsa pack`. Another stride is byte-identical to the
core *at the same stride* and nothing else — it trades fit time for density, it
does not change the wire.

`--verify` decodes the temp file with the scalar core before the rename, using
the same `--threads` count as the encode. Workers own contiguous frame ranges;
the collector reads the source in order, so memory stays bounded. The output is
never replaced by an unverified file.

- `fir` — AVX2 `fit` / `pack_fused` on x86-64.
- `fir` on aarch64 — NEON `pack_fused`: the 64-tap dot is 16 `vmlal_s16`
  instead of 64 scalar multiply-adds. NEON is baseline on ARM64, so there is no
  runtime dispatch. The bytes are identical to the scalar coder. This x86
  benchmark host cannot execute the NEON path, so no NEON speed is quoted here;
  measure it on real ARM64 hardware before quoting it.
- `container::encode_fir` — full `.ldsa` bytes in memory. One thread delegates
  to the core writer with the accelerated callback; six threads encode whole
  frames in parallel and assemble the same superblock and index.
- `ldsa-fast` — streaming CLI. It binds at most one batch of frames in memory
  (`batch_cap`, max 64), writes to `OUT.<pid>.<nanos>.tmp` and atomically renames on success,
  and attaches the canonical `HASH` chunk and any DSF tag. `--verify` re-reads
  the output through `FrameReader` with per-frame CRC, payload equality and the
  `HASH` comparison, so verification stays in the same memory envelope.
- `encode_fir_streaming_controlled` — the library path with an `EncodeProgress`
  callback and `AtomicBool` cancellation. Use this rather than raw thread
  control.

Tests: `cargo test --release` runs cross-decode parity, a 1t/6t container
equality and byte-equality test against the scalar core, and a streaming
round-trip with bounded progress and cancellation. Speed tables:
`docs/BENCHMARKS.md`.

## Diagnostic environment switches

These exist to A/B the kernels on a given CPU, not as tuning knobs. Unset means
"pick the best path this CPU reports"; every forced path still checks the CPU
and falls back rather than executing an illegal instruction.

| variable | values | effect |
|---|---|---|
| `LDSA_LPC_SIMD` | `off`, `popcnt`, `avx2` | force the LPC pair-count kernel |
| `LDSA_PRED_SIMD` | `off`, `scalar`, `branched`, `avx2` | force the prediction loop; `branched` is the pre-2026 scalar baseline kept for measurement |
| `LDSA_PRED_TILE` | `0` | select the whole-plane path instead of the tiled one |

None of them change the bytes written — only the time to write them.

Release notes: `docs/RELEASE-NOTES-0.13.1.md`.