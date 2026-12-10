# ldsa-fast 0.9.0 — release notes

**Date:** 2026-12-08
**Licence:** `GPL-3.0-only`, with a commercial licence for closed-source embedding
**Depends on:** `ldsa-core` 0.9.0 (MIT OR Apache-2.0), wire revision 1

`ldsa-fast` is the accelerated FIR encoder for the **LDSA** container: AVX2 on
x86-64, NEON on aarch64, and a parallel streaming writer. It is a speed
add-on, not a different codec. Every frame is assembled by
`ldsa_core::format::frame_image`, so the output is **byte-identical** to the
scalar reference; the parity test enforces it.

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

Corpus: 184 DSF files scanned, **183 valid** — 13.98 h of DSD, 57,945 MB
uncompressed. 64 KiB frames; one truncated source is rejected. Full method and
per-rate tables are in `docs/BENCHMARKS.md`.

| config | ratio | encode throughput | DSD64 stereo real time | peak RSS |
|---|---:|---:|---:|---:|
| scalar `ldsa` 1t | 1.852× | 5.03 MB/s | 7.1× | 8 MB |
| `ldsa-fast` 1t | 1.852× | 15.51 MB/s | 22.0× | 10 MB |
| `ldsa-fast` 6t | 1.852× | 65.62 MB/s | 92.9× | 20 MB |
| WavPack 5.8.1 `-h` 1t | 1.828× | 13.28 MB/s | 18.8× | 15 MB |
| WavPack 5.8.1 `-h` mt | 1.827× | 36.79 MB/s | 52.1× | 17 MB |
| tier 1 roundtrip, 6t | 1.852× | 64.82 MB/s roundtrip | 894 s wall | 20 MB |

Density is not a paid tier: all LDSA rows share the same ratio. A commercial
licence buys speed and the right to link into closed source, nothing else.

## Assets

- `ldsa-fast-v0.9.0-x86_64-unknown-linux-gnu.tar.gz`
- `ldsa-fast-v0.9.0-x86_64-unknown-linux-musl.tar.gz` (static)
- `SHA256SUMS`

Each tarball contains `ldsa-fast` and `ldsa-fast-bench`, the licence texts and
the benchmark table.

## Licence

`ldsa-fast` is **GPL-3.0-only**. A commercial licence is available for embedding
it in closed-source products; see `COMMERCIAL.md`. It depends on `ldsa-core`
(MIT OR Apache-2.0) and never the reverse. The specification is CC BY 4.0 and
the conformance vectors are CC0 1.0; the specification text is not bundled here,
while the CC0 test vector ships with the source package.
