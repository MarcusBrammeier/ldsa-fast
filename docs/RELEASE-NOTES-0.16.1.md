# ldsa-fast 0.16.1 — release notes

Documentation patch. **No code change, no output change, no speed change.**
`0.16.1` builds byte-identical archives to `0.16.0` and depends on
`ldsa-core` **0.16.0**.

## What changed

- The README's determinism row no longer claims SHA-256 parity with 0.14.1.
  It now says: identical SHA-256 across scalar, 1t and Nt *within a release*;
  0.16.0 writes smaller archives than 0.15.0 by design.
- Release notes: 18 tests (the previous count said 19), and the public-set
  note now covers all seven studio DSD256 files, including Sound Liaison.

This release exists to refresh the crates.io/docs.rs page, which renders the
README shipped inside the crate.

## Verifying

`cargo test --release` → 18 passed; clippy clean; archives byte-identical to
0.16.0 on the public corpus.
