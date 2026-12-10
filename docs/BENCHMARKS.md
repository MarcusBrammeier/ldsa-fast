# ldsa-fast benchmarks

The canonical reference results and methodology live in the core repository:
[`ldsa/docs/BENCHMARKS.md`](https://github.com/MarcusBrammeier/ldsa/blob/main/docs/BENCHMARKS.md).

No benchmark results are duplicated here. Throughput depends on the host,
storage, corpus, compiler and thread count; run the shared
`benchmarks/sweep.sh` from the `ldsa` repository on your own corpus and compare
`ldsa-fast` against the scalar reference on the same machine.

`ldsa-fast`-specific settings:

- `--threads 1` and `--threads N`, default `--stride 16`.
- `ldsa-fast` output is required to be byte-identical to the scalar core; the
  parity test enforces that, so speed is the only product difference.
- WavPack comparison, when used: `wavpack -h -y -q --threads=N -o <out>`.
- `padding_normalized` is not a failure: DSF pads each channel's final block
  with zeros, while the container stores only `total_bits_per_channel`.
