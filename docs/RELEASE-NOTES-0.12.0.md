# ldsa-fast 0.12.0 — release notes

Minor release. Built against `ldsa-core` 0.12.0 (caret `0.12.x`). Encoding is
unchanged and the output remains byte-identical to the scalar core.

## Changes

- **Tag-triggered release workflow** produces Linux x86_64 gnu/musl, Linux
  ARM64, macOS arm64/x86_64 and Windows x86_64 tarballs with SHA-256 sums and
  build provenance attestations.
- **Docs.rs example** for the FIR fit/pack/unpack path.
- **Security reporting** now accepts encoder issues through this repository's
  advisory flow as well as the core repository's.
- CI continues to check the crate against the published core, not only local
  `main`.

No encoder or wire change: 0.11.x archives and 0.12.0 archives are identical for
the same input.
