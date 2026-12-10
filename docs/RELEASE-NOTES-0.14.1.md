# ldsa-fast 0.14.1 — release notes

Patch release. Requires `ldsa-core` 0.14.1; encoder output and container wire
are unchanged.

## Fixes

- `unpack --threads` now validates 1..=64. 0.14.0 rejected `--threads 0` and
  `--threads 65` on `encode` and `audit` but silently clamped them on `unpack`;
  all three exit 2 with `--threads must be 1..=64`.
- `ldsa-fast --verify` returns the worker's error message once; the
  `frame N: frame N:` double prefix is gone.
