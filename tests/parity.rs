//! Cross-decode parity: a model or payload produced by one codec must decode
//! under the other.  The model is a wire format (82 bytes), so this is the
//! seam the container relies on.

use std::path::PathBuf;

fn vectors() -> PathBuf {
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    if local.join("base.dsf").exists() {
        local
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/vectors")
    }
}

#[test]
fn core_and_fast_cross_decode() {
    let path = vectors().join("base.dsf");
    let dsf = ldsa_core::dsf::read_dsf(path.to_str().unwrap()).expect("read base.dsf");
    let container = ldsa_core::dsf::from_dsf(&dsf, 4096);
    assert!(!container.frames.is_empty());

    for frame in &container.frames {
        for payload in &frame.payload {
            // fast encodes, core decodes.
            let pm = ldsa_fast::fir::fit(payload);
            let pblob = ldsa_fast::fir::pack_fused(payload, &pm);
            let cm = ldsa_core::fir::FirModel::from_bytes(&pm.to_bytes()).expect("model bytes");
            let back = ldsa_core::fir::unpack(&pblob, payload.len(), &cm).expect("core decode");
            assert_eq!(&back, payload, "core failed to decode a fast blob");

            // core encodes, fast decodes.
            let cm = ldsa_core::fir::fit(payload);
            let cblob = ldsa_core::fir::pack(payload, &cm);
            let pm = ldsa_fast::fir::FirModel::from_bytes(&cm.to_bytes()).expect("model bytes");
            let back = ldsa_fast::fir::unpack(&cblob, payload.len(), &pm).expect("fast decode");
            assert_eq!(&back, payload, "fast failed to decode a core blob");

            assert_eq!(pblob, cblob, "the two encoders disagree on the bytes");
        }
    }
}
