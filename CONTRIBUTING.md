# Contributing to ldsa-fast

`ldsa-fast` is **GPL-3.0-only plus a commercial licence**. It does not accept
external code contributions: a patch accepted from a third party would make
commercial relicensing impossible without a signed contributor licence
agreement, and the project is not offering one at this stage.

Bug reports are welcome, especially:

- a file where `ldsa-fast` and `ldsa pack` differ by one byte (that is a bug,
  not an optimization);
- a crash or illegal instruction on a CPU that reports the required features;
- a case where `--verify` disagrees with a clean decode.

Please include the `ldsa-fast --version` output, the CPU model, the command line,
and the `ldsa audit` result of the failing file. Do not attach copyrighted music;
a synthesized fixture is enough.

The parity contract is absolute: every frame image is assembled by
`ldsa_core::format::frame_image`, and a change that alters the bytes at the
default `--stride 16` is a wire change, not a speed change.

This project follows the [Code of Conduct](CODE_OF_CONDUCT.md).
