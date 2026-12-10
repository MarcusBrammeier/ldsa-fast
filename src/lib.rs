#![allow(clippy::needless_range_loop)] // hot loops index several arrays in lockstep
#![allow(clippy::too_many_arguments)] // kernel signatures keep the state explicit
#![allow(clippy::type_complexity)] // pipeline iterator state is a tuple of buffers
#![allow(unknown_lints, clippy::chunks_exact_to_as_chunks)] // fixed stride is the point

//! Accelerated LDSA encoder: AVX2 and NEON FIR kernels and a parallel streaming
//! writer.
//!
//! This crate is licensed **GPL-3.0-only**, with a commercial licence available
//! for closed-source embedding (see `COMMERCIAL.md` at the repository root).  It
//! depends on `ldsa-core`, never the reverse: the wire format has one
//! implementation and it lives in the MIT/Apache-2.0 core.
//!
//! The encoder is a *speed* product, not a density fence.  It writes exactly the
//! bytes `ldsa-core`'s scalar path writes, so a reader cannot tell which one
//! produced a file, and an accelerated file is readable by any conformant
//! decoder.
//!
//! # Examples
//!
//! Fit, encode and decode one channel:
//!
//! ```
//! let payload = vec![0xAAu8; 512];
//! let model = ldsa_fast::fir::fit(&payload);
//! let blob = ldsa_fast::fir::pack_fused(&payload, &model);
//! let back = ldsa_fast::fir::unpack(&blob, payload.len(), &model).expect("decode");
//! assert_eq!(back, payload);
//! ```

pub mod container;
pub mod decode;
pub mod fir;
