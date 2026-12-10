#![no_main]

use libfuzzer_sys::fuzz_target;
use ldsa_core::format::from_planar;

// The accelerated encoder must be byte-identical to the core FIR encoder for
// every container the core can express. The old harness only reached this code
// when random bytes happened to decode (magic + superblock CRC + frame CRCs),
// which is effectively never. Build a valid Container directly from the fuzzer
// input instead, so the kernels are exercised on every iteration.
fuzz_target!(|data: &[u8]| {
    if data.len() < 16 {
        return;
    }
    let ch = 1 + (data[0] as usize % 8);
    let bit_order = data[1] & 1;
    let pb = [4096usize, 8192, 16384, 32768, 65536][data[2] as usize % 5];
    let nframes = 1 + (data[3] as usize % 3);
    let total = pb * nframes;

    let mut planar: Vec<Vec<u8>> = Vec::with_capacity(ch);
    for c in 0..ch {
        let mut x = (data[4 + (c % (data.len() - 4))] as u64) | 1;
        let mut plane = Vec::with_capacity(total);
        for i in 0..total {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            plane.push((x >> 24) as u8 ^ data[(4 + i) % data.len()]);
        }
        planar.push(plane);
    }

    let mut c = from_planar(&planar, 2_822_400, pb, 0);
    c.sb.bit_order = bit_order;
    let capacity = c.frames.len() as u64 * pb as u64 * 8;
    let tail = (data[4] as u64 % 64).min(capacity.saturating_sub(1));
    c.sb.total_bits_per_channel = capacity - tail;
    if c.sb.total_bits_per_channel == 0 {
        return;
    }

    let core = ldsa_core::format::encode_fir(&c, false, false);
    let fast = ldsa_fast::container::encode_fir(&c, 2);
    assert_eq!(
        fast, core,
        "ldsa-fast diverged from ldsa-core (ch={ch}, payload={pb}, order={bit_order})"
    );
});
