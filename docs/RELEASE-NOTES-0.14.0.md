# ldsa-fast 0.14.0 — release notes

Requires `ldsa-core` 0.14.0 (LDSAM v3). The container wire and encoder output
are unchanged.

## `--verify` runs in parallel

`verify_stream_parallel` reused the ordered `decode::pipeline` instead of its
own per-worker `sync_channel(2)` queues. The old pool drained worker 0 to
completion before polling worker 1, so 88–99% of frames serialized as the file
grew. Verification now scales like `audit` instead of running effectively
single-threaded.

Because the pipeline is shared, `verify` also inherits the strict preamble
(`stream::plan_file`), so an unflagged `PRIO` chunk is rejected instead of
verified as clean.

## Failure handling

- A panicking reader thread surfaces as an error instead of silently ending
  the stream.
- `audit` fails when the decoded frame count differs from the superblock, so a
  crashed worker cannot produce `CLEAN` on a truncated archive.
- `unpack` drops its writer before unlinking a failed temp file, fixing a
  Windows sharing-violation leak; the temp file no longer survives a decode
  error.
- `read_dsf_tag` caps the tag at `EXT_MAX`; a hostile DSF header can no longer
  request an arbitrarily large allocation.
- The worker's error message is printed once; the `frame N: frame N:` double
  prefix is gone.
- `--threads` is validated as 1..=64 on `encode`, `audit` and `unpack`.

## Benchmarks

The sanitized reference run and method are in the core repository's
`docs/BENCHMARKS.md`; the corpus is private, so only aggregate results are
published. The shared harness reproduces the sweep on a local corpus.
