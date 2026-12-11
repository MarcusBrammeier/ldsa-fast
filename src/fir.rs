//! FIR v2 frame codec: per-frame linear prediction with an integer-only
//! prediction path and a static per-frame probability table.
//!
//! Wire model (what a frame carries), per channel:
//!
//! ```text
//! weights  64 x i8      prediction taps, w[0] applies to the most recent bit
//! scale    u16 LE       bin multiplier, used as (|pred| * scale) >> 16
//! probs    16 x u8      P(residual == 0) per bin, stored as the top 8 bits of
//!                       the 11-bit coder probability (decoded as p8 * 8)
//! ```
//!
//! Conventions, fixed:
//! * a payload bit 0 means +1 and bit 1 means -1;
//! * `predicted_bit = 0 if pred >= 0 else 1`, so a tie predicts bit 0;
//! * `residual = bit ^ predicted_bit`, so residual 0 means the prediction held;
//! * the history register starts at 0x5555_5555_5555_5555 (alternating signs,
//!   zero DC) and carries nothing across frames;
//! * `scale` is the multiplier. |pred| <= 64 * 128 = 8192 and scale <= 65535,
//!   so |pred| * scale <= 536,870,912 and fits u32 with no overflow, no division
//!   and no divide-by-zero;
//! * every probability byte must be in 1..=255 on decode: 0 would collapse the
//!   coder interval to zero width.

use ldsa_core::codec::{RangeDecoder, RangeEncoder};

pub const TAPS: usize = 64;
pub const BINS: usize = 16;
pub const WINDOWS: usize = TAPS / 8;
pub const HIST_INIT: u64 = 0x5555_5555_5555_5555;
/// Bytes a model occupies on the wire: 64 weights + 2 scale + 16 probs.
pub const MODEL_LEN: usize = TAPS + 2 + BINS;

/// A frame's serialized model. 82 bytes per channel.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FirModel {
    pub weights: [i8; TAPS],
    pub bin_scale: u16,
    pub probs: [u8; BINS],
}

impl FirModel {
    /// The 82 bytes as they go on the wire.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(TAPS + 2 + BINS);
        v.extend(self.weights.iter().map(|&w| w as u8));
        v.extend_from_slice(&self.bin_scale.to_le_bytes());
        v.extend_from_slice(&self.probs);
        v
    }

    /// Parse and validate. Hostile input must not reach the coder.
    pub fn from_bytes(b: &[u8]) -> Result<Self, String> {
        if b.len() != TAPS + 2 + BINS {
            return Err(format!(
                "fir model is {} bytes, expected {}",
                b.len(),
                TAPS + 2 + BINS
            ));
        }
        let mut weights = [0i8; TAPS];
        for i in 0..TAPS {
            weights[i] = b[i] as i8;
        }
        let bin_scale = u16::from_le_bytes([b[TAPS], b[TAPS + 1]]);
        if bin_scale == 0 {
            return Err("fir model has a zero bin scale".into());
        }
        let mut probs = [0u8; BINS];
        for i in 0..BINS {
            let p = b[TAPS + 2 + i];
            if p == 0 {
                // p8 = 0 would decode to a zero-width interval.
                return Err("fir model has a zero probability byte".into());
            }
            probs[i] = p;
        }
        Ok(FirModel {
            weights,
            bin_scale,
            probs,
        })
    }

    #[inline(always)]
    fn p11(&self, bin: usize) -> u32 {
        // p8 in 1..=255 -> 8..=2040, strictly inside the coder's (0, 2048).
        // `probs` is a public field, so clamp here rather than trusting every
        // caller to have gone through `from_bytes`.
        (self.probs[bin].max(1) as u32) << 3
    }
}

/// Byte-LUT: 8 windows x 256 entries of i16 partial sums (4 KiB), built by
/// bit-doubling. Per bit the prediction is 8 lookups + 7 adds.
pub struct ByteLut {
    lut: [i16; WINDOWS * 256],
}

impl ByteLut {
    pub fn new(w: &[i8; TAPS]) -> Self {
        let mut lut = [0i16; WINDOWS * 256];
        for win in 0..WINDOWS {
            let base = win * 256;
            // Doubling: entry b is the sum for the bits of b, built from the
            // highest bit down so each step adds one weight.
            // Entry b is sum_i s_i * w_i with s_i = +1 for a zero bit and -1 for
            // a one, so the empty byte is +sum(w) and each set bit subtracts 2w.
            lut[base] = w[win * 8..win * 8 + 8].iter().map(|&v| v as i16).sum();
            for bit in 0..8 {
                let step = 1usize << bit;
                let wv = w[win * 8 + bit] as i16;
                for b in 0..step {
                    lut[base + step + b] = lut[base + b] - 2 * wv;
                }
            }
        }
        ByteLut { lut }
    }

    /// `hist` bit i is the bit i steps back; bit 0 is the most recent.
    #[inline(always)]
    pub fn predict(&self, hist: u64) -> i32 {
        let mut s = 0i32;
        let mut h = hist;
        for win in 0..WINDOWS {
            s += self.lut[win * 256 + (h & 0xFF) as usize] as i32;
            h >>= 8;
        }
        s
    }
}

#[inline(always)]
pub(crate) fn bin_of(pred: i32, scale: u16) -> usize {
    // Guaranteed overflow-free: |pred| <= 8192, scale <= 65535.
    (((pred.unsigned_abs() * scale as u32) >> 16) as usize).min(BINS - 1)
}

#[inline(always)]
pub fn predicted_bit(pred: i32) -> u32 {
    if pred >= 0 {
        0
    } else {
        1
    }
}

/// Pack the payload's bits, MSB-first inside each byte, into `u64` words whose
/// bit `i` is the sequence's bit `i` (LSB-first inside the word).
///
/// This is the layout `lpc` used internally; producing it once lets the
/// autocorrelation, the prediction pass and the two encoder passes all read the
/// same buffer instead of materialising a byte-per-bit `Vec` each.
pub fn pack_bits(payload: &[u8]) -> Vec<u64> {
    let mut w = vec![0u64; (payload.len() * 8).div_ceil(64)];
    pack_bits_into(payload, &mut w);
    w
}

/// [`pack_bits`] into a caller-owned word buffer. Eight payload bytes are one
/// word, so a big-endian load and a 64-bit reverse replace 64 bit tests.
pub fn pack_bits_into(payload: &[u8], w: &mut [u64]) {
    let mut k = 0usize;
    let mut it = payload.chunks_exact(8);
    for chunk in &mut it {
        let v = u64::from_be_bytes(chunk.try_into().unwrap()).reverse_bits();
        if let Some(dst) = w.get_mut(k) {
            *dst = v;
        }
        k += 1;
    }
    let rem = it.remainder();
    if !rem.is_empty() {
        let mut v = 0u64;
        for (j, &b) in rem.iter().enumerate() {
            v |= (b as u64) << (56 - 8 * j);
        }
        if let Some(dst) = w.get_mut(k) {
            *dst = v.reverse_bits();
        }
    }
}

#[inline(always)]
pub fn bit_at(words: &[u64], i: usize) -> u32 {
    ((words[i >> 6] >> (i & 63)) & 1) as u32
}

/// Reusable scratch for `fit`, one per worker thread. A frame's fit used to
/// allocate a bit-per-byte `Vec`, an `f32` copy of the same bits and an `i32`
/// prediction per bit: ~1 MB of scratch per channel per 16 KB frame. Nothing in
/// here crosses a frame boundary, so a thread-local arena is enough.
#[derive(Default)]
struct FitScratch {
    words: Vec<u64>,
    preds: Vec<i16>,
    /// Signed quantized bin per bit: `+|bin|+1` for a zero prediction,
    /// `-(|bin|+1)` for a one. Stored by `fit` so the encoder does not have to
    /// redo the eight LUT lookups per bit in `pack`.
    bins: Vec<i8>,
    /// One byte per bit, built only by the AVX2 predict path: `vpmaddubsw`
    /// multiplies bytes, so the packed words have to be unpacked first.
    bits8: Vec<u8>,
}

thread_local! {
    static FIT_SCRATCH: std::cell::RefCell<FitScratch> = std::cell::RefCell::new(FitScratch::default());
}

/// Levinson-Durbin with 0.1% diagonal loading, on a +/-1 sequence.
///
/// The autocorrelation is computed with POPCNT over packed words rather than one
/// multiply per bit: for +/-1 samples, sum(x_t * x_{t-d}) = n - 2 * popcount of
/// the bits differing at distance d. That sum is an exact integer, and the float
/// path accumulated the same integer exactly (|sum| <= 32768 < 2^53), so the
/// coefficients - and therefore the encoded bytes - are unchanged.
pub fn lpc(words: &[u64], n: usize, p: usize) -> Vec<f64> {
    lpc_full(words, n, p).0
}

/// Pairs counted for lag `d` over `words`, with bits at or past `valid` masked
/// off. Split out so the popcount can be dispatched: at the default x86-64
/// baseline `count_ones()` lowers to the software fallback, and this loop is
/// 31% of a one-core encode.
#[inline(always)]
fn count_pairs_generic(words: &[u64], d: usize, valid: usize) -> u64 {
    let q = d / 64;
    let s = d % 64;
    let mut count = 0u64;
    for i in 0..words.len() {
        let base = i * 64;
        if base >= valid {
            break;
        }
        let keep = (valid - base).min(64);
        let mask = if keep == 64 {
            u64::MAX
        } else {
            (1u64 << keep) - 1
        };
        // Bit p of (words >> d) is b_{p+d}. `d` is a bit offset, so it spans
        // whole words: shifting a u64 by d >= 64 is a panic in debug and a
        // masked shift in release, which silently corrupted every lag above 64.
        let src = i + q;
        let shifted = if src >= words.len() {
            0
        } else if s == 0 {
            words[src]
        } else {
            (words[src] >> s)
                | if src + 1 < words.len() {
                    words[src + 1] << (64 - s)
                } else {
                    0
                }
        };
        count += ((words[i] ^ shifted) & mask).count_ones() as u64;
    }
    count
}

/// Same sum with the hardware POPCNT instruction (SSE4.2-era, not in the
/// baseline target). Integer-exact, so the coefficients cannot move. The loop
/// is duplicated rather than calling the generic one: `target_feature` does not
/// propagate into a callee unless it inlines, and a silent fallback here would
/// look like a fast path that is not one.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "popcnt")]
unsafe fn count_pairs_popcnt(words: &[u64], d: usize, valid: usize) -> u64 {
    let q = d / 64;
    let s = d % 64;
    let mut count = 0u64;
    for i in 0..words.len() {
        let base = i * 64;
        if base >= valid {
            break;
        }
        let keep = (valid - base).min(64);
        let mask = if keep == 64 {
            u64::MAX
        } else {
            (1u64 << keep) - 1
        };
        let src = i + q;
        let shifted = if src >= words.len() {
            0
        } else if s == 0 {
            words[src]
        } else {
            (words[src] >> s)
                | if src + 1 < words.len() {
                    words[src + 1] << (64 - s)
                } else {
                    0
                }
        };
        count += ((words[i] ^ shifted) & mask).count_ones() as u64;
    }
    count
}

/// Four words (32 bytes) at a time: XOR the shifted view, then popcount with a
/// 4-bit nibble LUT through `vpshufb` and widen with `vpsadbw`. Byte-lane
/// counts are 0..=8, so one `sad` per block cannot overflow.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn count_pairs_avx2(words: &[u64], d: usize, valid: usize) -> u64 {
    use std::arch::x86_64::*;
    let q = d / 64;
    let s = d % 64;
    let full_words = valid / 64;
    let lut = _mm256_setr_epi8(
        0, 1, 1, 2, 1, 2, 2, 3, 1, 2, 2, 3, 2, 3, 3, 4, 0, 1, 1, 2, 1, 2, 2, 3, 1, 2, 2, 3, 2, 3,
        3, 4,
    );
    let low_mask = _mm256_set1_epi8(0x0F);
    let zero = _mm256_setzero_si256();
    let mut acc = _mm256_setzero_si256();
    let mut count = 0u64;
    let mut i = 0usize;
    // Needs words[i+q .. i+q+4] and the following word for the carry-in.
    while i + 4 <= full_words && i + q + 5 <= words.len() {
        let cur = _mm256_loadu_si256(words.as_ptr().add(i) as *const __m256i);
        let a = _mm256_loadu_si256(words.as_ptr().add(i + q) as *const __m256i);
        let b = _mm256_loadu_si256(words.as_ptr().add(i + q + 1) as *const __m256i);
        // Per 64-bit lane, lane k of `b` is the word after lane k of `a`, so the
        // two shifts give exactly the bit-shifted view the scalar loop builds.
        // The count is a runtime value, so these must be the register-count
        // forms: the `_si64` immediates require a const.
        let sh = if s == 0 {
            a
        } else {
            let rs = _mm_cvtsi32_si128(s as i32);
            let ls = _mm_cvtsi32_si128((64 - s) as i32);
            _mm256_or_si256(_mm256_srl_epi64(a, rs), _mm256_sll_epi64(b, ls))
        };
        let v = _mm256_xor_si256(cur, sh);
        let lo = _mm256_and_si256(v, low_mask);
        let hi = _mm256_and_si256(_mm256_srli_epi16(v, 4), low_mask);
        let pc = _mm256_add_epi8(_mm256_shuffle_epi8(lut, lo), _mm256_shuffle_epi8(lut, hi));
        acc = _mm256_add_epi64(acc, _mm256_sad_epu8(pc, zero));
        i += 4;
    }
    // Widen the accumulator and fold it.
    let lanes: [u64; 4] = std::mem::transmute(acc);
    count += lanes.iter().sum::<u64>();
    // Tail: whatever is left, with the same masking as the scalar path.
    for i in i..words.len() {
        let base = i * 64;
        if base >= valid {
            break;
        }
        let keep = (valid - base).min(64);
        let mask = if keep == 64 {
            u64::MAX
        } else {
            (1u64 << keep) - 1
        };
        let src = i + q;
        let shifted = if src >= words.len() {
            0
        } else if s == 0 {
            words[src]
        } else {
            (words[src] >> s)
                | if src + 1 < words.len() {
                    words[src + 1] << (64 - s)
                } else {
                    0
                }
        };
        count += ((words[i] ^ shifted) & mask).count_ones() as u64;
    }
    count
}

/// Which popcount the process resolved to: 0 generic, 1 popcnt, 2 avx2.
/// `LDSA_LPC_SIMD=off|popcnt|avx2` forces one for A/B; the default takes the
/// best the CPU reports.
pub fn lpc_popcount_mode() -> u8 {
    use std::sync::OnceLock;
    static MODE: OnceLock<u8> = OnceLock::new();
    *MODE.get_or_init(|| {
        let forced = std::env::var("LDSA_LPC_SIMD").ok();
        let want = match forced.as_deref() {
            Some("off") => 0u8,
            Some("popcnt") => 1,
            Some("avx2") => 2,
            _ => 3,
        };
        if want == 0 {
            return 0;
        }
        #[cfg(target_arch = "x86_64")]
        {
            let avx2 = std::is_x86_feature_detected!("avx2");
            let popcnt = std::is_x86_feature_detected!("popcnt");
            if want == 2 && avx2 {
                return 2;
            }
            if want == 1 && popcnt {
                return 1;
            }
            if want == 3 {
                // Measured on a DSD64 reference file, --jobs 1: AVX2 9.57 s, POPCNT 11.87 s,
                // generic 14.24 s (lpc 377 / 2643 / 5045 ms). AVX2 first.
                if avx2 {
                    return 2;
                }
                if popcnt {
                    return 1;
                }
            }
        }
        0
    })
}

#[inline(always)]
fn count_pairs(words: &[u64], d: usize, valid: usize) -> u64 {
    #[cfg(target_arch = "x86_64")]
    match lpc_popcount_mode() {
        1 => return unsafe { count_pairs_popcnt(words, d, valid) },
        2 => return unsafe { count_pairs_avx2(words, d, valid) },
        _ => {}
    }
    count_pairs_generic(words, d, valid)
}

/// `lpc` plus the normalised autocorrelation it built, so a caller can compute
/// `w^T R w` without another pass over the bits.
pub(crate) fn lpc_full(words: &[u64], n: usize, p: usize) -> (Vec<f64>, Vec<f64>) {
    if n <= p + 1 {
        return (vec![0.0; p], vec![0.0; p + 1]);
    }
    let mut r = vec![0.0f64; p + 1];
    r[0] = 1.0; // n / n
    for d in 1..=p {
        // Bit p of (w >> d) is b_{p+d}, so a word XOR counts pairs (p, p+d); the
        // valid range is p in [0, n-d).
        let valid = n - d;
        let count = count_pairs(words, d, valid);
        // The sum runs over the valid pairs, not over n.
        let terms = valid as f64;
        r[d] = (terms - 2.0 * count as f64) / terms;
    }
    if r[0] <= 1e-12 {
        return (vec![0.0; p], r);
    }
    // Diagonal loading: a 5th-order noise shaper puts near-nulls in R. A 1e-6
    // floor keeps the recursion off an exact zero without biasing the solve;
    // 1e-3 measured at -8% on the quiet DSD64 loser and about -2% on the DSD128
    // and DSD256 categories (docs/IDEAS.md, 2026-12-11) because it shaded the
    // near-null directions that carry the modulator's long-horizon state.
    r[0] *= 1.000001;
    let mut a = vec![0.0f64; p + 1];
    let mut e = r[0];
    for i in 1..=p {
        let mut acc = r[i];
        for j in 1..i {
            acc += a[j] * r[i - j];
        }
        let k = -acc / e;
        let prev = a.clone();
        a[i] = k;
        for j in 1..i {
            a[j] = prev[j] + k * prev[i - j];
        }
        e *= 1.0 - k * k;
        if e <= 1e-12 {
            break;
        }
    }
    let a: Vec<f64> = a[1..].iter().map(|v| -v).collect();
    (a, r)
}

/// The two bin histograms the model is built from.
pub(crate) type Counts = ([u32; BINS], [u32; BINS]);

/// One byte in, its eight bits MSB-first as eight bytes out (0 or 1). Building
/// this table lets `expand_bits` turn a payload into a byte-per-bit plane eight
/// bits at a time instead of a shift and mask per bit.
const fn expand_table() -> [u64; 256] {
    let mut t = [0u64; 256];
    let mut b = 0usize;
    while b < 256 {
        let mut w = 0u64;
        let mut k = 0usize;
        while k < 8 {
            if (b >> (7 - k)) & 1 != 0 {
                w |= 1u64 << (8 * k);
            }
            k += 1;
        }
        t[b] = w;
        b += 1;
    }
    t
}
static EXPAND8: [u64; 256] = expand_table();

/// Expand `payload`'s bits MSB-first into one byte per bit. `out` must hold `n`.
fn expand_bits(payload: &[u8], n: usize, out: &mut [u8]) {
    let full = n / 8;
    for i in 0..full {
        let w = EXPAND8[payload[i] as usize].to_le_bytes();
        out[8 * i..8 * i + 8].copy_from_slice(&w);
    }
    let rem = n - 8 * full;
    if rem > 0 {
        let w = EXPAND8[payload[full] as usize].to_le_bytes();
        out[8 * full..n].copy_from_slice(&w[..rem]);
    }
}

/// Which predict path to run: 0 = byte LUT, 2 = AVX2. `LDSA_PRED_SIMD` forces
/// one for A/B; a forced AVX2 on a CPU without it still falls back, so the
/// override cannot be a way to execute an illegal instruction.
fn pred_simd_mode() -> u8 {
    // This runs once per channel of every frame on every worker thread. The
    // environment lock is global, so an uncached lookup serialised the workers.
    static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *MODE.get_or_init(pred_simd_mode_uncached)
}

fn pred_simd_mode_uncached() -> u8 {
    let forced = std::env::var("LDSA_PRED_SIMD").ok();
    match forced.as_deref() {
        // "off" is the shipping scalar path (branchless); "branched" is the
        // scalar loop, kept only as the A/B baseline.
        Some("off") | Some("scalar") => return 0,
        Some("branched") => return 1,
        Some("avx2") => {
            #[cfg(target_arch = "x86_64")]
            if std::is_x86_feature_detected!("avx2") {
                return 2;
            }
            return 0;
        }
        _ => {}
    }
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        return 2;
    }
    0
}

/// Predict, bin, cache the signed bin and count the residual, branchlessly: the
/// counter update is masked rather than jumped on, which is worth 1.5x on its
/// own because the residual is close to a coin flip.
#[inline(always)]
fn predict_bins_scalar(
    words: &[u64],
    n: usize,
    lut: &ByteLut,
    scale: u16,
    bins: &mut [i8],
) -> Counts {
    let mut c0 = [0u32; BINS];
    let mut c1 = [0u32; BINS];
    let mut hist = HIST_INIT;
    for t in 0..n {
        let pred = lut.predict(hist);
        let bin = bin_of(pred, scale);
        let code = (bin as i8) + 1;
        bins[t] = if pred >= 0 { code } else { -code };
        let bit = bit_at(words, t);
        let same = (bit ^ predicted_bit(pred)) ^ 1;
        c0[bin] += same;
        c1[bin] += 1 - same;
        hist = (hist << 1) | bit as u64;
    }
    (c0, c1)
}

/// The original loop, kept as the `LDSA_PRED_SIMD=branched` reference: one
/// counter bumped under a branch instead of two bumped under a mask.
#[inline(always)]
fn predict_bins_scalar_branched(
    words: &[u64],
    n: usize,
    lut: &ByteLut,
    scale: u16,
    bins: &mut [i8],
) -> Counts {
    let mut c0 = [0u32; BINS];
    let mut c1 = [0u32; BINS];
    let mut hist = HIST_INIT;
    for t in 0..n {
        let pred = lut.predict(hist);
        let bin = bin_of(pred, scale);
        let code = (bin as i8) + 1;
        bins[t] = if pred >= 0 { code } else { -code };
        let bit = bit_at(words, t);
        if bit ^ predicted_bit(pred) == 0 {
            c0[bin] += 1;
        } else {
            c1[bin] += 1;
        }
        hist = (hist << 1) | bit as u64;
    }
    (c0, c1)
}

/// Bits per tile. The byte-per-bit plane for a 64 KiB frame is 512 KiB, which
/// does not fit the 256 KiB L2 of this host, so writing the whole plane and then
/// walking it back costs more than the dot product itself. A 4 KiB tile plus the
/// 64-byte history halo is written and read while still in L1.
pub(crate) const PRED_STRIP: usize = 4096;

/// Expand the bits `[s - TAPS, e)` of `payload` into `strip`, one byte per bit:
/// `strip[b - (s - TAPS)]` is bit `b`. `s` must be a multiple of 8 and `>= TAPS`.
fn expand_strip(payload: &[u8], s: usize, e: usize, strip: &mut [u8]) {
    let base = s - TAPS; // bit index of strip[0]
    let first = base / 8;
    let last = e.div_ceil(8); // exclusive
    let span = e - base;
    for i in first..last {
        let w = EXPAND8[payload[i] as usize].to_le_bytes();
        let dst = 8 * i - base;
        let take = (span - dst).min(8);
        strip[dst..dst + take].copy_from_slice(&w[..take]);
    }
}

/// Dot products for bits `s..e` against the history held in `strip`
/// (`strip[0]` is bit `s - TAPS`), eight bits per iteration, with the bin and
/// residual updates kept branchless.
///
/// SAFETY: caller checked `avx2`; `s >= TAPS`; `strip.len() >= e - s + TAPS`;
/// the vector loop only runs while `t + 8 <= e`, so the last two 32-byte loads
/// end at `strip[e - s + TAPS]`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn predict_core_avx2(
    strip: &[u8],
    s: usize,
    e: usize,
    wrev: &[i8; TAPS],
    wtot: i32,
    scale: u16,
    bins: &mut [i8],
    c0: &mut [u32; BINS],
    c1: &mut [u32; BINS],
) {
    use std::arch::x86_64::*;
    let w0 = _mm256_loadu_si256(wrev.as_ptr() as *const __m256i);
    let w1 = _mm256_loadu_si256(wrev.as_ptr().add(32) as *const __m256i);
    let ones = _mm256_set1_epi16(1);
    let mut t = s;
    macro_rules! dot {
        ($k:expr) => {{
            let o = t - s + $k;
            let a = _mm256_loadu_si256(strip.as_ptr().add(o) as *const __m256i);
            let b = _mm256_loadu_si256(strip.as_ptr().add(o + 32) as *const __m256i);
            let v = _mm256_add_epi16(_mm256_maddubs_epi16(a, w0), _mm256_maddubs_epi16(b, w1));
            _mm256_madd_epi16(v, ones)
        }};
    }
    while t + 8 <= e {
        let v0 = dot!(0);
        let v1 = dot!(1);
        let v2 = dot!(2);
        let v3 = dot!(3);
        let v4 = dot!(4);
        let v5 = dot!(5);
        let v6 = dot!(6);
        let v7 = dot!(7);
        let a = _mm256_hadd_epi32(v0, v1);
        let b = _mm256_hadd_epi32(v2, v3);
        let c = _mm256_hadd_epi32(v4, v5);
        let d = _mm256_hadd_epi32(v6, v7);
        let e2 = _mm256_hadd_epi32(a, b);
        let f2 = _mm256_hadd_epi32(c, d);
        let e3 = _mm256_add_epi32(e2, _mm256_permute2x128_si256(e2, e2, 0x01));
        let f3 = _mm256_add_epi32(f2, _mm256_permute2x128_si256(f2, f2, 0x01));
        let mut lo = [0i32; 8];
        let mut hi = [0i32; 8];
        _mm256_storeu_si256(lo.as_mut_ptr() as *mut __m256i, e3);
        _mm256_storeu_si256(hi.as_mut_ptr() as *mut __m256i, f3);
        for k in 0..8 {
            let dot = if k < 4 { lo[k] } else { hi[k - 4] };
            let pred = wtot - 2 * dot;
            let bin = bin_of(pred, scale);
            let code = (bin as i8) + 1;
            *bins.get_unchecked_mut(t + k) = if pred >= 0 { code } else { -code };
            let bit = *strip.get_unchecked(t - s + TAPS + k);
            let same = ((bit ^ predicted_bit(pred) as u8) ^ 1) as u32;
            c0[bin] += same;
            c1[bin] += 1 - same;
        }
        t += 8;
    }
    // At most seven bits left over: scalar, same arithmetic.
    for tt in t..e {
        let mut acc = 0i32;
        for i in 0..TAPS {
            acc += wrev[i] as i32 * strip[tt - s + i] as i32;
        }
        let pred = wtot - 2 * acc;
        let bin = bin_of(pred, scale);
        let code = (bin as i8) + 1;
        bins[tt] = if pred >= 0 { code } else { -code };
        let bit = strip[tt - s + TAPS];
        let same = ((bit ^ predicted_bit(pred) as u8) ^ 1) as u32;
        c0[bin] += same;
        c1[bin] += 1 - same;
    }
}

/// The AVX2 predictor. Bits `0..TAPS` have a partial history, so they take the
/// byte LUT; everything after that runs through `predict_core_avx2`, either over
/// one whole plane (`LDSA_PRED_TILE=0`) or tile by tile.
///
/// SAFETY: caller checked `avx2`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn predict_bins_avx2(
    payload: &[u8],
    n: usize,
    lut: &ByteLut,
    weights: &[i8; TAPS],
    scale: u16,
    bins: &mut [i8],
    strip_buf: &mut Vec<u8>,
    tile: bool,
) -> Counts {
    let mut c0 = [0u32; BINS];
    let mut c1 = [0u32; BINS];
    let wtot: i32 = weights.iter().map(|&w| w as i32).sum();
    let mut wrev = [0i8; TAPS];
    for i in 0..TAPS {
        wrev[i] = weights[TAPS - 1 - i];
    }
    let head = n.min(TAPS);
    // The first TAPS bits need the history they do not have; expand just those
    // payload bytes and walk them through the LUT.
    let mut head_bits = [0u8; TAPS];
    expand_bits(payload, head, &mut head_bits);
    let mut hist = HIST_INIT;
    for t in 0..head {
        let pred = lut.predict(hist);
        let bin = bin_of(pred, scale);
        let code = (bin as i8) + 1;
        bins[t] = if pred >= 0 { code } else { -code };
        let bit = head_bits[t];
        let same = ((bit ^ predicted_bit(pred) as u8) ^ 1) as u32;
        c0[bin] += same;
        c1[bin] += 1 - same;
        hist = (hist << 1) | bit as u64;
    }
    if n <= TAPS {
        return (c0, c1);
    }
    if tile {
        let need = PRED_STRIP + TAPS;
        if strip_buf.len() < need {
            strip_buf.resize(need, 0);
        }
        let mut s = TAPS;
        while s < n {
            let e = (s + PRED_STRIP).min(n);
            expand_strip(payload, s, e, &mut strip_buf[..e - s + TAPS]);
            predict_core_avx2(
                &strip_buf[..e - s + TAPS],
                s,
                e,
                &wrev,
                wtot,
                scale,
                bins,
                &mut c0,
                &mut c1,
            );
            s = e;
        }
    } else {
        // One plane: strip[0] is bit 0, so the core is called with s = TAPS.
        if strip_buf.len() < n {
            strip_buf.resize(n, 0);
        }
        expand_strip(payload, TAPS, n, &mut strip_buf[..n]);
        predict_core_avx2(
            &strip_buf[..n],
            TAPS,
            n,
            &wrev,
            wtot,
            scale,
            bins,
            &mut c0,
            &mut c1,
        );
    }
    (c0, c1)
}

/// `LDSA_PRED_TILE=0` selects the whole-plane path, for A/B.
fn pred_tile_enabled() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LDSA_PRED_TILE").ok().as_deref() != Some("0"))
}

/// The 64-bit history at `t`: bit `j` is the bit `j` steps back, which is
/// `reverse_bits` of the packed window starting at `t - TAPS`.
#[inline(always)]
fn hist_at(words: &[u64], t: usize) -> u64 {
    let i = t - TAPS;
    let w = i >> 6;
    let sh = i & 63;
    let mut x = words[w] >> sh;
    if sh != 0 {
        if let Some(&next) = words.get(w + 1) {
            x |= next << (64 - sh);
        }
    }
    x.reverse_bits()
}

/// Strided histogram: predict and count every `stride`-th bit, and never write
/// the bin plane. The caller must then encode with `pack_fused`.
///
/// The history is read straight out of the packed words instead of walking every
/// bit to shift it in; that walk was 1086 ms on a DSD64 file and dominated the pass.
fn predict_bins_sampled(
    words: &[u64],
    n: usize,
    lut: &ByteLut,
    scale: u16,
    stride: usize,
) -> Counts {
    let mut c0 = [0u32; BINS];
    let mut c1 = [0u32; BINS];
    let mut t = TAPS;
    while t < n {
        let pred = lut.predict(hist_at(words, t));
        let bin = bin_of(pred, scale);
        let bit = bit_at(words, t);
        let same = (bit ^ predicted_bit(pred)) ^ 1;
        c0[bin] += same;
        c1[bin] += 1 - same;
        // A caller may pass a stride that cannot be added without wrapping.
        t = t.saturating_add(stride);
    }
    (c0, c1)
}

/// Dispatch: AVX2 when the CPU (or `LDSA_PRED_SIMD=avx2`) says so, else the
/// branchless byte-LUT loop. Both produce identical `bins` and counts.
fn predict_bins(
    payload: &[u8],
    words: &[u64],
    n: usize,
    lut: &ByteLut,
    weights: &[i8; TAPS],
    scale: u16,
    bins: &mut [i8],
    bits8: &mut Vec<u8>,
    stride: usize,
) -> Counts {
    if stride > 1 {
        return predict_bins_sampled(words, n, lut, scale, stride);
    }
    #[cfg(target_arch = "x86_64")]
    if pred_simd_mode() == 2 {
        // SAFETY: mode 2 is only returned when avx2 was detected.
        return unsafe {
            predict_bins_avx2(
                payload,
                n,
                lut,
                weights,
                scale,
                bins,
                bits8,
                pred_tile_enabled(),
            )
        };
    }
    if pred_simd_mode() == 0 {
        predict_bins_scalar(words, n, lut, scale, bins)
    } else {
        predict_bins_scalar_branched(words, n, lut, scale, bins)
    }
}

/// Fused predict + encode: the same dots as `predict_core_avx2`, but each
/// prediction is coded immediately instead of being written to a bin plane.
///
/// SAFETY: caller checked `avx2`; `s >= TAPS`; `strip.len() >= e - s + TAPS`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn pack_core_avx2(
    strip: &[u8],
    s: usize,
    e: usize,
    wrev: &[i8; TAPS],
    wtot: i32,
    scale: u16,
    probs: &[u8; BINS],
    st: &mut ldsa_core::codec::RcState,
) {
    use std::arch::x86_64::*;
    let w0 = _mm256_loadu_si256(wrev.as_ptr() as *const __m256i);
    let w1 = _mm256_loadu_si256(wrev.as_ptr().add(32) as *const __m256i);
    let ones = _mm256_set1_epi16(1);
    let mut t = s;
    macro_rules! dot {
        ($k:expr) => {{
            let o = t - s + $k;
            let a = _mm256_loadu_si256(strip.as_ptr().add(o) as *const __m256i);
            let b = _mm256_loadu_si256(strip.as_ptr().add(o + 32) as *const __m256i);
            let v = _mm256_add_epi16(_mm256_maddubs_epi16(a, w0), _mm256_maddubs_epi16(b, w1));
            _mm256_madd_epi16(v, ones)
        }};
    }
    while t + 8 <= e {
        let v0 = dot!(0);
        let v1 = dot!(1);
        let v2 = dot!(2);
        let v3 = dot!(3);
        let v4 = dot!(4);
        let v5 = dot!(5);
        let v6 = dot!(6);
        let v7 = dot!(7);
        let a = _mm256_hadd_epi32(v0, v1);
        let b = _mm256_hadd_epi32(v2, v3);
        let c = _mm256_hadd_epi32(v4, v5);
        let d = _mm256_hadd_epi32(v6, v7);
        let e2 = _mm256_hadd_epi32(a, b);
        let f2 = _mm256_hadd_epi32(c, d);
        let e3 = _mm256_add_epi32(e2, _mm256_permute2x128_si256(e2, e2, 0x01));
        let f3 = _mm256_add_epi32(f2, _mm256_permute2x128_si256(f2, f2, 0x01));
        let mut lo = [0i32; 8];
        let mut hi = [0i32; 8];
        _mm256_storeu_si256(lo.as_mut_ptr() as *mut __m256i, e3);
        _mm256_storeu_si256(hi.as_mut_ptr() as *mut __m256i, f3);
        for k in 0..8 {
            let dot = if k < 4 { lo[k] } else { hi[k - 4] };
            let pred = wtot - 2 * dot;
            let bin = bin_of(pred, scale);
            let bit = *strip.get_unchecked(t - s + TAPS + k) as u32;
            st.encode((probs[bin] as u32) << 3, bit ^ (pred < 0) as u32);
        }
        t += 8;
    }
    for tt in t..e {
        let mut acc = 0i32;
        for i in 0..TAPS {
            acc += wrev[i] as i32 * strip[tt - s + i] as i32;
        }
        let pred = wtot - 2 * acc;
        let bin = bin_of(pred, scale);
        let bit = strip[tt - s + TAPS] as u32;
        st.encode((probs[bin] as u32) << 3, bit ^ (pred < 0) as u32);
    }
}

/// NEON port of the fused predict+encode loop. NEON is baseline on aarch64, so
/// there is no runtime dispatch: this is the path every ARM64 build takes.
///
/// The scalar loop compiles to 64 widening multiply-adds per output bit; this
/// does the same 64 taps in 16 `vmlal_s16` instructions (four 16-tap blocks,
/// each split into low/high halves). The sum is integer-exact and the bin and
/// coder calls are unchanged, so the bytes are identical to the scalar path.
///
/// SAFETY: caller ensured `s >= TAPS` and `strip.len() >= e - s + TAPS`.
#[cfg(target_arch = "aarch64")]
unsafe fn pack_core_neon(
    strip: &[u8],
    s: usize,
    e: usize,
    wrev: &[i8; TAPS],
    wtot: i32,
    scale: u16,
    probs: &[u8; BINS],
    st: &mut ldsa_core::codec::RcState,
) {
    use std::arch::aarch64::*;
    let w0 = vld1q_s8(wrev.as_ptr());
    let w1 = vld1q_s8(wrev.as_ptr().add(16));
    let w2 = vld1q_s8(wrev.as_ptr().add(32));
    let w3 = vld1q_s8(wrev.as_ptr().add(48));
    let ws = [w0, w1, w2, w3];
    let mut t = s;
    while t + 8 <= e {
        for k in 0..8 {
            let o = t - s + k;
            let mut acc = vdupq_n_s32(0);
            for (j, w) in ws.iter().enumerate() {
                let a = vld1q_u8(strip.as_ptr().add(o + j * 16));
                let alo = vreinterpretq_s16_u16(vmovl_u8(vget_low_u8(a)));
                let ahi = vreinterpretq_s16_u16(vmovl_u8(vget_high_u8(a)));
                let wlo = vmovl_s8(vget_low_s8(*w));
                let whi = vmovl_s8(vget_high_s8(*w));
                acc = vmlal_s16(acc, vget_low_s16(alo), vget_low_s16(wlo));
                acc = vmlal_s16(acc, vget_high_s16(alo), vget_high_s16(wlo));
                acc = vmlal_s16(acc, vget_low_s16(ahi), vget_low_s16(whi));
                acc = vmlal_s16(acc, vget_high_s16(ahi), vget_high_s16(whi));
            }
            let dot = vaddvq_s32(acc);
            let pred = wtot - 2 * dot;
            let bin = bin_of(pred, scale);
            let bit = *strip.get_unchecked(t - s + TAPS + k) as u32;
            st.encode((probs[bin] as u32) << 3, bit ^ (pred < 0) as u32);
        }
        t += 8;
    }
    for tt in t..e {
        let mut acc = 0i32;
        for i in 0..TAPS {
            acc += wrev[i] as i32 * strip[tt - s + i] as i32;
        }
        let pred = wtot - 2 * acc;
        let bin = bin_of(pred, scale);
        let bit = strip[tt - s + TAPS] as u32;
        st.encode((probs[bin] as u32) << 3, bit ^ (pred < 0) as u32);
    }
}

/// One-pass encode: predict, bin and code in a single walk, with no bin plane.
/// Needs probabilities from a model that did not fill one (see `fit_sampled`).
#[cfg(target_arch = "aarch64")]
unsafe fn pack_fused_neon(
    payload: &[u8],
    n: usize,
    m: &FirModel,
    st: &mut ldsa_core::codec::RcState,
) {
    let mut wrev = [0i8; TAPS];
    for i in 0..TAPS {
        wrev[i] = m.weights[TAPS - 1 - i];
    }
    let wtot: i32 = m.weights.iter().map(|&w| w as i32).sum();
    let head = n.min(TAPS);
    let mut head_bits = [0u8; TAPS];
    expand_bits(payload, head, &mut head_bits);
    let lut = ByteLut::new(&m.weights);
    let mut hist = HIST_INIT;
    for t in 0..head {
        let pred = lut.predict(hist);
        let bin = bin_of(pred, m.bin_scale);
        let bit = head_bits[t] as u32;
        st.encode((m.probs[bin] as u32) << 3, bit ^ (pred < 0) as u32);
        hist = (hist << 1) | bit as u64;
    }
    if n <= TAPS {
        return;
    }
    let mut strip = [0u8; PRED_STRIP + TAPS];
    let mut s = TAPS;
    while s < n {
        let e = (s + PRED_STRIP).min(n);
        let len = e - s + TAPS;
        expand_strip(payload, s, e, &mut strip[..len]);
        pack_core_neon(&strip[..len], s, e, &wrev, wtot, m.bin_scale, &m.probs, st);
        s = e;
    }
}

/// One-pass encode: predict, bin and code in a single walk, with no bin plane.
/// Needs probabilities from a model that did not fill one (see `fit_sampled`).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn pack_fused_avx2(
    payload: &[u8],
    n: usize,
    m: &FirModel,
    st: &mut ldsa_core::codec::RcState,
) {
    let mut wrev = [0i8; TAPS];
    for i in 0..TAPS {
        wrev[i] = m.weights[TAPS - 1 - i];
    }
    let wtot: i32 = m.weights.iter().map(|&w| w as i32).sum();
    let head = n.min(TAPS);
    let mut head_bits = [0u8; TAPS];
    expand_bits(payload, head, &mut head_bits);
    let lut = ByteLut::new(&m.weights);
    let mut hist = HIST_INIT;
    for t in 0..head {
        let pred = lut.predict(hist);
        let bin = bin_of(pred, m.bin_scale);
        let bit = head_bits[t] as u32;
        st.encode((m.probs[bin] as u32) << 3, bit ^ (pred < 0) as u32);
        hist = (hist << 1) | bit as u64;
    }
    if n <= TAPS {
        return;
    }
    let mut strip = [0u8; PRED_STRIP + TAPS];
    let mut s = TAPS;
    while s < n {
        let e = (s + PRED_STRIP).min(n);
        let len = e - s + TAPS;
        expand_strip(payload, s, e, &mut strip[..len]);
        pack_core_avx2(&strip[..len], s, e, &wrev, wtot, m.bin_scale, &m.probs, st);
        s = e;
    }
}

/// Fused encode entry point, falling back to the two-pass `pack` if the stream
/// overruns its buffer or the CPU has no AVX2.
pub fn pack_fused(payload: &[u8], m: &FirModel) -> Vec<u8> {
    let cap = payload.len() + payload.len() / 4 + 64;
    let mut buf = vec![0u8; cap];
    match pack_fused_into(payload, m, &mut buf) {
        Some(n) => {
            buf.truncate(n);
            buf
        }
        None => pack(payload, m),
    }
}

/// Whether the fused path may use the architecture kernel. The fused coder
/// bypasses `predict_bins`, so it must consult the same `LDSA_PRED_SIMD`
/// override rather than always taking AVX2/NEON.
fn fused_simd_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(fused_simd_enabled_uncached)
}

fn fused_simd_enabled_uncached() -> bool {
    match std::env::var("LDSA_PRED_SIMD").ok().as_deref() {
        Some("off") | Some("scalar") | Some("branched") => return false,
        _ => {}
    }
    #[cfg(target_arch = "x86_64")]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(target_arch = "aarch64")]
    {
        true
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        false
    }
}

/// [`pack_fused`] into a caller-owned buffer, returning the stream length, or
/// `None` if the buffer was too small or the AVX2 path overran it.
///
/// The streaming encoder keeps one buffer per worker: the memset is only paid
/// once instead of once per channel of every frame, and no `&mut [u8]` is ever
/// built over uninitialised memory.
pub fn pack_fused_into(payload: &[u8], m: &FirModel, buf: &mut [u8]) -> Option<usize> {
    // The fused kernels read `m.probs[bin]` directly (they bypass `p11`), so a
    // caller-built model with a zero entry would hang the encoder. Clamp once
    // here — 82 bytes on the stack — so every kernel below is safe.
    let clamped = FirModel {
        weights: m.weights,
        bin_scale: m.bin_scale,
        probs: m.probs.map(|p| p.max(1)),
    };
    let m = &clamped;
    #[cfg(target_arch = "x86_64")]
    {
        let n = payload.len() * 8;
        if fused_simd_enabled() {
            let mut st = ldsa_core::codec::RcState::new(buf);
            // SAFETY: avx2 detected above.
            unsafe { pack_fused_avx2(payload, n, m, &mut st) };
            return st.finish();
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        let n = payload.len() * 8;
        if fused_simd_enabled() {
            let mut st = ldsa_core::codec::RcState::new(buf);
            // SAFETY: NEON is baseline on aarch64; no runtime dispatch needed.
            unsafe { pack_fused_neon(payload, n, m, &mut st) };
            return st.finish();
        }
    }
    // Other targets: scalar coder, copied into the caller's buffer.
    #[allow(unreachable_code)]
    {
        let v = pack(payload, m);
        if v.len() <= buf.len() {
            buf[..v.len()].copy_from_slice(&v);
            Some(v.len())
        } else {
            None
        }
    }
}

/// Fit a model to one frame's payload bytes. Encoder-side only: this is the one
/// place floating point is allowed, and nothing it computes crosses the wire
/// except the quantized model.
pub fn fit(payload: &[u8]) -> FirModel {
    FIT_SCRATCH.with(|s| fit_into(payload, &mut s.borrow_mut(), 1, true))
}

/// Fit without filling the bin plane, estimating the 16 probabilities from every
/// `stride`-th bit. Pair with `pack_fused`, which recomputes the predictions.
pub fn fit_sampled(payload: &[u8], stride: usize) -> FirModel {
    let stride = stride
        .max(1)
        .checked_next_power_of_two()
        .unwrap_or(usize::MAX);
    FIT_SCRATCH.with(|s| fit_into(payload, &mut s.borrow_mut(), stride, false))
}

fn fit_into(payload: &[u8], s: &mut FitScratch, stride: usize, empirical: bool) -> FirModel {
    let n = payload.len() * 8;
    s.words.clear();
    s.words.resize(n.div_ceil(64), 0);
    pack_bits_into(payload, &mut s.words);
    let tl = if ldsa_core::format::phase::on() {
        Some(std::time::Instant::now())
    } else {
        None
    };
    let (a, r) = lpc_full(&s.words, n, TAPS);
    if let Some(t0) = tl {
        ldsa_core::format::phase::since(ldsa_core::format::phase::FIT_LPC, t0);
    }
    let max_abs = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let qmax = 127.0f64;
    let mut weights = [0i8; TAPS];
    if max_abs > 1e-12 {
        for (i, v) in a.iter().enumerate() {
            weights[i] = ((v / max_abs) * qmax).round().clamp(-qmax, qmax) as i8;
        }
    }

    if !empirical {
        // sigma from w^T R w instead of the actual predictions: one pass then
        // predicts, bins, counts and caches the bins, with no i16 prediction
        // array and no 131k-element mean_sq.
        let mut var = 0.0f64;
        for i in 0..TAPS {
            for j in 0..TAPS {
                var += (weights[i] as f64) * (weights[j] as f64) * r[i.abs_diff(j)];
            }
        }
        let sigma = var.max(1.0).sqrt();
        let step = (2.5 * sigma).max(1.0);
        let bin_scale = (BINS as f64 * 65536.0 / step)
            .max(1.0)
            .round()
            .clamp(1.0, 65535.0) as u16;
        let lut = ByteLut::new(&weights);
        s.bins.clear();
        // `predict_bins` returns early for stride > 1 without touching the bin
        // plane, so filling 512 KiB there was pure waste.
        if stride == 1 {
            s.bins.resize(n, 0);
        }
        let tp = if ldsa_core::format::phase::on() {
            Some(std::time::Instant::now())
        } else {
            None
        };
        let (c0, c1) = predict_bins(
            payload,
            &s.words,
            n,
            &lut,
            &weights,
            bin_scale,
            &mut s.bins,
            &mut s.bits8,
            stride,
        );
        if let Some(t0) = tp {
            ldsa_core::format::phase::since(ldsa_core::format::phase::FIT_PRED, t0);
        }
        let mut probs = [0u8; BINS];
        for b in 0..BINS {
            let a0 = c0[b] as f64 + 1.0;
            let a1 = c1[b] as f64 + 1.0;
            let p11 = (2048.0 * a0 / (a0 + a1)).round().clamp(8.0, 2040.0);
            probs[b] = (p11 / 8.0).round().clamp(1.0, 255.0) as u8;
        }
        return FirModel {
            weights,
            bin_scale,
            probs,
        };
    }
    // Two passes: predictions, then the spread that scales the bins.
    let lut = ByteLut::new(&weights);
    let mut hist = HIST_INIT;
    let tp = if ldsa_core::format::phase::on() {
        Some(std::time::Instant::now())
    } else {
        None
    };
    s.preds.clear();
    s.preds.reserve(n);
    for t in 0..n {
        s.preds.push(lut.predict(hist) as i16);
        hist = (hist << 1) | bit_at(&s.words, t) as u64;
    }
    if let Some(t0) = tp {
        ldsa_core::format::phase::since(ldsa_core::format::phase::FIT_PRED, t0);
    }
    let nf = n.max(1) as f64;
    let mean_sq: f64 = s
        .preds
        .iter()
        .map(|&p| (p as f64) * (p as f64))
        .sum::<f64>()
        / nf;
    // `preds` are integer sums of +/-i8 weights, so the spread must be measured in
    // those same units: bin = |pred| / (2.5 sigma) * BINS becomes
    // (|pred| * num) >> 16 with num = BINS * 65536 / (2.5 sigma).
    let step_i = (2.5 * mean_sq.sqrt()).max(1.0);
    let num = (BINS as f64 * 65536.0 / step_i).max(1.0);
    let bin_scale = num.round().clamp(1.0, 65535.0) as u16;

    // Residual counts per bin with the exact integer path the decoder will run.
    let tc = if ldsa_core::format::phase::on() {
        Some(std::time::Instant::now())
    } else {
        None
    };
    let mut c0 = [0u32; BINS];
    let mut c1 = [0u32; BINS];
    s.bins.clear();
    s.bins.resize(n, 0);
    for (t, &pred16) in s.preds.iter().enumerate() {
        let pred = pred16 as i32;
        let bin = bin_of(pred, bin_scale);
        let code = (bin as i8) + 1;
        s.bins[t] = if pred >= 0 { code } else { -code };
        let same = (bit_at(&s.words, t) ^ predicted_bit(pred)) ^ 1;
        c0[bin] += same;
        c1[bin] += 1 - same;
    }
    if let Some(t0) = tc {
        ldsa_core::format::phase::since(ldsa_core::format::phase::FIT_COUNT, t0);
    }
    let mut probs = [0u8; BINS];
    for b in 0..BINS {
        let a0 = c0[b] as f64 + 1.0;
        let a1 = c1[b] as f64 + 1.0;
        let p11 = (2048.0 * a0 / (a0 + a1)).round().clamp(8.0, 2040.0);
        probs[b] = (p11 / 8.0).round().clamp(1.0, 255.0) as u8;
    }

    FirModel {
        weights,
        bin_scale,
        probs,
    }
}

/// Code one frame with a pre-fitted model.
pub fn pack(payload: &[u8], m: &FirModel) -> Vec<u8> {
    let lut = ByteLut::new(&m.weights);
    let words = pack_bits(payload);
    let n = payload.len() * 8;
    let mut e = RangeEncoder::new();
    let mut hist = HIST_INIT;
    for t in 0..n {
        let pred = lut.predict(hist);
        let bin = bin_of(pred, m.bin_scale);
        let bit = bit_at(&words, t);
        let residual = bit ^ predicted_bit(pred);
        e.encode(m.p11(bin), residual);
        hist = (hist << 1) | bit as u64;
    }
    e.finish()
}

/// Decode one frame into a caller-owned buffer. `payload_len` is the exact
/// number of bytes to reproduce.
///
/// The old decoder built a byte-per-bit `Vec` (8x the payload) and then packed
/// it with a second pass; this writes each finished byte straight into `out`.
pub fn unpack_into(
    blob: &[u8],
    payload_len: usize,
    m: &FirModel,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let lut = ByteLut::new(&m.weights);
    let mut d = RangeDecoder::new(blob);
    let mut hist = HIST_INIT;
    out.clear();
    out.resize(payload_len, 0);
    for byte in out.iter_mut() {
        let mut acc = 0u8;
        for _ in 0..8 {
            let pred = lut.predict(hist);
            let bin = bin_of(pred, m.bin_scale);
            let residual = d.decode(m.p11(bin));
            let bit = residual ^ predicted_bit(pred);
            acc = (acc << 1) | bit as u8;
            hist = (hist << 1) | bit as u64;
        }
        *byte = acc;
    }
    Ok(())
}

/// Allocating form, kept for tests.
pub fn unpack(blob: &[u8], payload_len: usize, m: &FirModel) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    unpack_into(blob, payload_len, m, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod fused_tests {
    use super::*;

    /// The fused path (AVX2 on x86, NEON on aarch64) must write exactly the
    /// scalar coder's bytes at every length, including the head, the strip
    /// boundaries and a tail that is not a multiple of eight.
    #[test]
    fn fused_matches_scalar_across_lengths() {
        for len in [1usize, 7, 8, 9, 63, 64, 65, 255, 1024, 4095, 4096, 4097] {
            let payload: Vec<u8> = (0..len)
                .map(|i| (i.wrapping_mul(37) ^ (i >> 3)) as u8)
                .collect();
            let m = fit(&payload);
            let want = pack(&payload, &m);
            let got = pack_fused(&payload, &m);
            assert_eq!(got, want, "fused differs from scalar at len {len}");
        }
    }

    /// A zero probability byte is unrepresentable on the wire (`from_bytes`
    /// rejects it), but `probs` is a public field. Every encode entry point must
    /// clamp it to p8 = 1 instead of collapsing the coder interval and hanging.
    #[test]
    fn zero_probability_is_clamped_not_a_hang() {
        let payload: Vec<u8> = (0..4096usize).map(|i| (i.wrapping_mul(13)) as u8).collect();
        let mut zeroed = fit(&payload);
        zeroed.probs[0] = 0;
        let mut clamped = zeroed.clone();
        clamped.probs[0] = 1;
        let fused = pack_fused(&payload, &zeroed);
        assert_eq!(fused, pack_fused(&payload, &clamped));
        assert_eq!(fused, pack(&payload, &clamped));
        assert_eq!(unpack(&fused, payload.len(), &clamped).unwrap(), payload);
    }
}
