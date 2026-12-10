# Commercial licensing

Most of LDSA is permissively licensed and needs no conversation with anyone:
`ldsa-core` and `ldsa-cli` are **MIT OR Apache-2.0**, the specification is
**CC BY 4.0**, and the conformance vectors are **CC0 1.0**. If you are building
an open-source player, a Linux tool, or anything that can live with those
licences, you are done — no permission, no fee, no attribution beyond the
licence texts.

That includes embedding `ldsa-core` in a closed-source commercial product: yes,
under MIT or Apache-2.0, no contact required, provided the copyright and licence
notices are retained.

## `ldsa-fast` — GPL-3.0-only, or commercial

`ldsa-fast` is the AVX2/NEON encoder plus the threaded `audit`/`unpack` reader. It is publicly available
under **GPL-3.0-only**, so you can read it, build it, benchmark it, and ship it
inside anything that is itself GPL-3.0-compatible.

You need a commercial licence if you want to **link `ldsa-fast` into a
closed-source product** — a proprietary DAW plug-in, a DAP or streamer
firmware, a Windows/macOS application, an appliance image — without placing that
product under the GPL.

What a commercial licence grants:

- the right to embed, link and redistribute `ldsa-fast` in closed-source,
  commercially distributed software;
- the right to modify it for that purpose without publishing the modification;
- a per-product grant, not a per-seat one, for a stated platform and version;
- no obligation to expose the rest of your application.

What it does **not** do:

- **It does not make the output smaller.** The accelerated encoder writes
  byte-identical containers to the scalar one, by design. You are buying speed
  and the right to link, not density. There is no hidden "better" mode.
- It does not grant trademark rights beyond `TRADEMARK.md`.

Ask: open a **private security advisory** on this repository (Security → Report a
vulnerability), title it `commercial licence`, and include a way to reach you. The advisory is visible only to the maintainer until it is
published, so an NDA or stealth evaluation can start without a public issue.
Say in the first line if you need an NDA before disclosing anything; we will
move to a private channel before you share details. No address is published here
on purpose — it would only collect crawler spam before the repo has any traffic.

There is no C ABI yet. The decoder is a Rust library; a C or FFmpeg integration
needs a `cdylib` wrapper around `ldsa-core` (decode into caller-owned buffers),
which is a straightforward addition if an OEM needs it.

Pricing is quoted per product; there is no published price list, because the
range of deployments (a plug-in, a firmware image, a streaming service) is too
wide for one number.

## `ORIG` is wire, not product

The chunk, its FourCC, its JSON schema and its consumer rules are documented in
the core specification
(<https://github.com/MarcusBrammeier/ldsa/blob/main/spec/SPEC.md#orig-chunk-skippable-provenance-tag>)
and are part of the public format; a permissive decoder must be able to read a
file that carries one, and must never guess "native DSD" when it is absent. Any
implementer may read and write the chunk.

## Scope of this document

This document covers `ldsa-core`, `ldsa-cli` and `ldsa-fast` only. No other
component is licensed or described here.

This is a licensing statement, not legal advice, and it is not itself a licence
grant. The `ldsa-fast` grant is in `LICENSE-GPL-3.0`; the permissive grants for
`ldsa-core` and `ldsa-cli` are in the core repository (`LICENSE-MIT`,
`LICENSE-APACHE`, `LICENSE-SPEC`). If a commercial licence is agreed, it is
agreed in a signed document, not by reading this one.
