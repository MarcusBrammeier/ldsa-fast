# ldsa-fast 0.13.0 — release notes

Encoder unchanged: output is still byte-identical to `ldsa-core` for the same
input, and no wire revision changes. This release adds the threaded reader that
used to live in the permissive CLI.

Built against `ldsa-core` 0.13.0 (caret `0.13.x`), which adds
`ldsa_core::stream::plan_file` — the shared, file-backed decode preamble.

## New subcommands

```sh
ldsa-fast FILE.dsf OUT.ldsa [--threads N] [--stride N] [--verify]   # unchanged
ldsa-fast audit  FILE.ldsa [--threads N]
ldsa-fast unpack FILE.ldsa OUT.dsf|OUT.dff [--dff] [--threads N]
```

`audit` prints the same report shape as `ldsa audit` (channel count, frame
counts, `HASH` comparison, first bad frame, `CLEAN`/`FAILED`) and exits 1 when
the verdict is `FAILED`. `unpack` writes DSF or DSDIFF through the same ordered
consumer the encoder uses.

The reader is the former `ldsa-cli` pipeline: a reader thread, a credit window
of `4 * threads` frames, `threads` decode workers, and a collector that releases
frames in index order to one hasher or one writer. Peak memory stays
`O(threads)`, not `O(file)`.

## Measured

Four DSD64 tracks (637 MB, 6-vCPU host):

| pass | 1 worker | 6 workers | speed-up |
|---|---:|---:|---:|
| `audit` | 12.69 MB/s | 62.03 MB/s | 4.9× |
| `unpack` | 12.70 MB/s | 69.43 MB/s | 5.5× |

Both readers produce byte-identical output to `ldsa unpack` and to the source
master, and both agree with it on `HASH`.

## Compatibility

- Archives: unchanged; 0.12.x archives decode identically.
- `ldsa-fast` CLI: additive. The two-positional encode form is unchanged.
- Crate: new public module `decode` (`audit`, `unpack`, `AuditReport`).
