# ldsa-fast 0.9.1 — release notes

**Date:** 2026-12-08
**Licence:** `GPL-3.0-only`, with a commercial licence for closed-source embedding
**Depends on:** `ldsa-core` 0.9.0 (MIT OR Apache-2.0), wire revision 1

`ldsa-fast` is the fast FIR encoder for the **LDSA** container: AVX2 on
x86-64, NEON on aarch64, and a parallel streaming writer. It is a speed
add-on, not a different codec. Every frame is assembled by
`ldsa_core::format::frame_image`, so the output is **byte-identical** to the
scalar reference; the parity test enforces it.

**0.9.1 is a documentation, licensing and naming patch.** There is no codec,
wire-format, speed or compression change: 0.9.0 and 0.9.1 produce the same
bytes. The benchmark table is unchanged; see `docs/BENCHMARKS.md`.

## What changed

- Added `licenses/ldsa-core/` with the MIT and Apache-2.0 texts and the core
  `NOTICE`, so binary redistributors can carry the notices their dependency
  requires.
- Corrected `COMMERCIAL.md`: the in-tree aarch64 NEON kernel is part of this
  crate. Licensing for anything outside this crate is not described there. The
  `ORIG` chunk documentation pointer now names the core repository.
- Corrected `NOTICE` (the crate depends on `ldsa-core`) and the README's NEON
  testing claim; the x86 benchmark host cannot execute NEON, so no NEON speed
  is quoted.
- Removed the retired `accel` name from test names and benchmark output; the
  binary now prints `ldsa-fast`.
- Renamed legacy internal identifiers; there is no public API change.
- Added the source URL to the README and release notes.

## Install

```sh
cargo install ldsa-fast
# or, from this repository
cargo build --release
./target/release/ldsa-fast input.dsf output.ldsa --threads 6 --verify
```

`--stride N` samples every Nth bit when fitting the 16 probabilities; the
default is 16, which is the core's default and the setting that makes the
output byte-identical to `ldsa pack`. Another stride is byte-identical to the
core *at the same stride* and nothing else.

## Measured

Benchmark results are no longer published in this repository; they go stale
with host, corpus and tool versions. Reproduce them with the benchmark harness
on your own machine.

## Assets

- `ldsa-fast-v0.9.1-x86_64-unknown-linux-gnu.tar.gz`
- `ldsa-fast-v0.9.1-x86_64-unknown-linux-musl.tar.gz` (static)
- `SHA256SUMS`

Each tarball contains `ldsa-fast` and `ldsa-fast-bench`, the licence texts
(including the core's MIT/Apache notices), and the benchmark table.

## Licence and source

`ldsa-fast` is **GPL-3.0-only**. A commercial licence is available for embedding
it in closed-source products; see `COMMERCIAL.md`. It depends on `ldsa-core`
(MIT OR Apache-2.0) and never the reverse. The specification is CC BY 4.0 and
the conformance vectors are CC0 1.0; the specification text is not bundled here,
while the CC0 test vector ships with the source package.

Source: <https://github.com/MarcusBrammeier/ldsa-fast/tree/v0.9.1>
