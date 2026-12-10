#![no_main]

use libfuzzer_sys::fuzz_target;

// Parser path: any container the core can decode must re-encode to exactly the
// same bytes through the accelerated encoder. Keep this target seeded with
// tests/vectors so mutations spend their time inside the format, not on the
// magic/CRC gate.
fuzz_target!(|data: &[u8]| {
    if let Ok(container) = ldsa_core::format::decode(data) {
        let core = ldsa_core::format::encode_fir(&container, false, false);
        let fast = ldsa_fast::container::encode_fir(&container, 2);
        assert_eq!(fast, core, "ldsa-fast diverged from ldsa-core");
    }
});
