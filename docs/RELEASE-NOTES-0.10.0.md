# ldsa-fast 0.10.0 — release notes

**Date:** 2026-12-09
**Wire:** revision 2 (as written by `ldsa-core` 0.10.0)
**Licence:** `GPL-3.0-only`, commercial licence available (see `COMMERCIAL.md`)
**Requires:** `ldsa-core` 0.10.0

Ships with `ldsa` 0.10.0. The container format and the scalar codec are defined
there; these notes cover only what changed in the accelerated encoder.

## The output was corrupt and the exit code said otherwise

In 0.9.x, any channel that fell back to verbatim had its length written through
`len as u16`. At the default 65,536-byte frame size that truncates to 0, so the
frame is undecodable — and `ldsa-fast` wrote it, printed a byte count, and exited
0. Ten of eleven frames in the reproduction, with `ldsa audit` reporting
`FAILED` on the result:

```
ldsa-fast noise.dsf out.ldsa     # exit 0
ldsa audit out.ldsa              # frames 1 ok, 10 bad
```

Two separate defects, both fixed in `ldsa-core` 0.10.0 and adopted here:

- `FLAG_BLOB_LEN32` was never honoured on the encode side — there was no u32
  channel-length writer anywhere. `ldsa_core::format::push_channel_len` is now
  the single writer, and the flag is set exactly when `payload_bytes + 3` exceeds
  a `u16`.
- The frame-header body cap omitted the one-byte channel tag, so even 4–32 KiB
  frames were rejected as "stored payload length exceeds its cap". That cap now
  accounts for the tag and for the wide prefix.

Byte-identity with the scalar encoder is unchanged and is now tested against
material that actually exercises the verbatim branch:
`fast_and_core_produce_identical_bytes_for_incompressible_frames` asserts the two
encoders emit identical bytes at 4 KiB and 64 KiB.

## `--verify` could leave the corrupt file live

The CLI encoded, renamed the temp file over `out_path`, and only then verified.
A failed check therefore left a knowingly corrupt archive at the destination and
destroyed whatever had been there.

`encode_fir_streaming_verified` verifies the temp file **before** the rename and
removes it on failure, so `out_path` is only ever replaced by an archive that
passed. `--verify` now uses that path.

## Bounded verification

`verify_stream` read the extension tail with `read_to_end` from a
file-supplied offset, so a crafted `extension_offset` on a multi-gigabyte file
pulled the whole thing into RAM. The tail is now bounded by
`12 + EXT_MAX + FOOTER_LEN` and read with `take`.

`read_dsf_tag_range` no longer carries its own copy of the rule: it delegates to
`ldsa_core::dsf::tag_range`, which rejects a metadata offset inside the audio
payload. The local copy only checked the upper bound, so `metadata_offset = 1`
was accepted here while the core rejected it — and the encoder copied the whole
master into the archive as "artwork".

## Compatibility

| | 0.9.x → 0.10.0 |
|---|---|
| Output of a successful encode | unchanged where 0.9.x produced a valid file |
| Incompressible input | now encodes correctly; previously wrote an undecodable frame |
| `--verify` | verifies before replacing the destination |
| Needs `ldsa-core` | 0.10.0 |
