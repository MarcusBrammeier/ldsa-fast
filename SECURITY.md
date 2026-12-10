# Security policy

`ldsa-fast` is an encoder built on `ldsa-core`. Report issues through the
private advisory flow of the repository that owns the affected code:

- **Decoder, parser, framing, overflow or allocation:** the core repository,
  <https://github.com/MarcusBrammeier/ldsa/security/advisories/new>.
- **Encoder-only (wrong bytes, race, temp file, CLI):** this repository,
  <https://github.com/MarcusBrammeier/ldsa-fast/security/advisories/new>.

Include the input description, command, crate version, OS and CPU (AVX2 / NEON /
other). A synthetic file or a byte-level description is enough; do not attach
copyrighted audio.

Supported versions: the latest published release (currently 0.14.x).
