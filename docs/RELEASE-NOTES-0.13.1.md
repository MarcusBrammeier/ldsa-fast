# ldsa-fast 0.13.1 — release notes

Patch release. Encoder output is unchanged and remains byte-identical to
`ldsa-core` for the same input.

## Fixed

- **`ldsa-fast audit` no longer underflows its frame counter.** A reader-level
  failure (bad layout, a frame span larger than any legal frame, a truncated
  read) is delivered as the `u64::MAX` sentinel and counted as `bad` without a
  matching frame count. Printing `frames - bad` then panicked in a debug build
  and wrapped to `18446744073709551615` in release. It now uses
  `saturating_sub`; `ldsa audit` got the same defensive change.
- **`ldsa-fast unpack` rejects extra positional arguments** instead of silently
  ignoring them.

## Docs and packaging

- The README licence badge links to `LICENSE-GPL-3.0` (the old link was a 404).
- Description, the `Cargo.toml` dependency comment, `COMMERCIAL.md` and the
  README subtitle now describe `ldsa-fast` as the encoder **and** the threaded
  `audit`/`unpack` reader.
- Benchmark version range covers 0.13.x.
- `fuzz.yml` gained a `concurrency` group: pushing `main` and its tag no longer
  starts two identical 45-minute fuzz runs.

## Compatibility

- Archives: unchanged; 0.13.0 archives decode identically.
- CLI: additive/removal-of-silence only — a third positional argument to
  `unpack` is now an error.
