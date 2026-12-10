## What changed

## Checks

- [ ] `cargo fmt -- --check`
- [ ] `cargo clippy --all-targets --features bench -- -D warnings`
- [ ] `cargo test`
- [ ] `cargo test --release`
- [ ] Byte-identity: a default encode still matches `ldsa-core`'s output for
      the committed vectors (`tests/parity.rs`), or the wire change is called
      out explicitly.

## Notes for the reviewer
