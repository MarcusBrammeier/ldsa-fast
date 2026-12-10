//! Full-container FIR encoder using the accelerated AVX2 and multi-threaded
//! kernel (`ldsa-fast`, GPL-3.0-only).
//!
//! The wire format has exactly one implementation, and it lives in `ldsa-core`:
//! this crate supplies only the FIR fit/pack kernels and the parallel writer,
//! and every frame image is assembled by `ldsa_core::format::frame_image`.  The
//! model is the core's own sampled default, so the container written here is
//! byte-identical to the scalar path and a reader cannot tell which produced it.

/// Probability-subsample density. Fixed at the core's default (16) so the
/// accelerated output is byte-identical to `format::archive_streaming_fir_config`.
pub const PROBS_STRIDE: usize = 16;

use ldsa_core::canonical::{chunk_body, AudioHasher, HASH_FOURCC};
use ldsa_core::dsf::DsfStream;
use ldsa_core::fir::FirModel;
use ldsa_core::format::{
    disparity, frame_image, superblock_crc, validate, Container, Frame, Superblock,
    FLAG_BLOB_LEN32, FLAG_FIR, FLAG_FOOTER, FLAG_PAYLOAD_CODEC, MAGIC, SUPERBLOCK_LEN,
    VERSION_MAJOR, VERSION_MINOR,
};
use ldsa_core::frame::{FrameLayout, FrameReader};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};

/// One verifier frame result: `(header index, payload)` or `(frame, error)`.
type VerifyItem = Result<(u64, Vec<Vec<u8>>), (u64, String)>;

/// Result of a streaming fast encode.
#[derive(Clone, Debug)]
pub struct StreamStats {
    pub frames: u64,
    pub bytes: u64,
    pub seconds: f64,
}

/// Progress emitted after each batch is written.
#[derive(Clone, Copy, Debug)]
pub struct EncodeProgress {
    pub frames: u64,
    pub bytes_written: u64,
}

/// Per-worker coder buffer, allocated and zeroed once, then reused.
struct PackScratch {
    blob: Vec<u8>,
}

impl PackScratch {
    fn new() -> Self {
        PackScratch { blob: Vec::new() }
    }

    fn buffer(&mut self, cap: usize) -> &mut [u8] {
        if self.blob.len() < cap {
            self.blob.resize(cap, 0);
        }
        &mut self.blob[..cap]
    }
}

fn fast_fir(payload: &[u8], stride: usize, scratch: &mut PackScratch) -> (FirModel, usize) {
    // The default model must match the public core's default (probs_stride 16),
    // so the accelerated encoder is a speed product and not a density fence:
    // the bytes it writes are identical to `ldsa_core`'s scalar output.
    let m = crate::fir::fit_sampled(payload, stride);
    let cap = payload.len() + payload.len() / 4 + 64;
    let n = {
        let buf = scratch.buffer(cap);
        crate::fir::pack_fused_into(payload, &m, buf)
    }
    // An overrun means the stream exceeds 1.25x the payload, so FIR cannot beat
    // the raw tag. Re-encoding it only to discard it was wasted work.
    .unwrap_or(cap + 1);
    let core = FirModel::from_bytes(&m.to_bytes()).expect("fast model is 82 bytes");
    (core, n)
}

/// Build the per-channel `tag + length + data` body using the fast FIR kernel.
fn fast_frame_body(
    f: &Frame,
    sb: &Superblock,
    wide: bool,
    lsb: bool,
    stride: usize,
    scratch: &mut PackScratch,
) -> Vec<u8> {
    let ch = sb.channels as usize;
    let mut all = Vec::new();
    for c in 0..ch {
        let walk = ldsa_core::codec::reorder_bits(&f.payload[c], lsb);
        let (model, blob_len) = fast_fir(&walk, stride, scratch);
        let fir_len = ldsa_core::fir::MODEL_LEN + blob_len;
        let raw_len = f.payload[c].len();
        let need_k8 = fir_len.saturating_mul(100) > raw_len.saturating_mul(92);
        let k8 = if need_k8 {
            ldsa_core::codec::pack_payload_w(&walk, wide)
        } else {
            Vec::new()
        };
        let k8_len = if need_k8 { k8.len() } else { usize::MAX };
        // The prefix is `[tag][u16 len]`, or `[tag][u32 len]` when the frame
        // declares FLAG_BLOB_LEN32. A 65,536-byte channel cannot describe itself
        // in a u16; casting here wrote a zero length and produced a corrupt frame
        // that this encoder still reported as success.
        if raw_len <= k8_len && raw_len <= fir_len {
            all.push(0);
            ldsa_core::format::push_channel_len(&mut all, raw_len, wide);
            all.extend_from_slice(&f.payload[c]);
        } else if k8_len <= fir_len {
            all.push(1);
            ldsa_core::format::push_channel_len(&mut all, k8.len(), wide);
            all.extend_from_slice(&k8);
        } else {
            all.push(2);
            ldsa_core::format::push_channel_len(&mut all, fir_len, wide);
            all.extend_from_slice(&model.to_bytes());
            all.extend_from_slice(&scratch.blob[..blob_len]);
        }
    }
    all
}

fn fast_frame_image(
    sb: &Superblock,
    f: &Frame,
    wide: bool,
    lsb: bool,
    stride: usize,
    scratch: &mut PackScratch,
) -> Vec<u8> {
    let body = fast_frame_body(f, sb, wide, lsb, stride, scratch);
    frame_image(sb, f, &body).expect("fast frame body is valid")
}

/// Encode an in-memory Container as a current-wire FIR container.
///
/// `jobs == 1` uses the core writer; `jobs > 1` encodes whole frames in
/// parallel and writes them in order.  Both paths produce the same bytes.
pub fn encode_fir(container: &Container, jobs: usize) -> Vec<u8> {
    encode_fir_with_stride(container, jobs, PROBS_STRIDE)
}

/// [`encode_fir`] with an explicit probability-sampling stride. The default is
/// [`PROBS_STRIDE`], which is what makes the output byte-identical to the core's
/// default; a different stride matches the core only at the same setting.
///
/// Panics if `container` fails [`validate`]: a hand-built container with
/// inconsistent frame indices would otherwise be encoded into an archive the
/// decoder refuses.
pub fn encode_fir_with_stride(container: &Container, jobs: usize, stride: usize) -> Vec<u8> {
    if let Err(e) = validate(container) {
        panic!("invalid Container: {e}");
    }
    let pb = container.sb.payload_bytes as usize;
    let wide = pb.saturating_add(ldsa_core::format::FIR_CHANNEL_PREFIX) > u16::MAX as usize;
    let lsb = container.sb.bit_order == 0;
    let mut sb: Superblock = container.sb.clone();
    sb.version_major = VERSION_MAJOR;
    sb.version_minor = VERSION_MINOR;
    sb.flags = FLAG_PAYLOAD_CODEC | FLAG_FIR;
    if wide {
        sb.flags |= FLAG_BLOB_LEN32;
    }
    sb.context_k = 0;
    sb.index_offset = 0;

    let n = container.frames.len();
    let images = encode_frames_dynamic(&container.frames, &sb, wide, lsb, jobs, stride);

    let mut out =
        Vec::with_capacity(SUPERBLOCK_LEN + images.iter().map(Vec::len).sum::<usize>() + n * 8);
    out.extend_from_slice(&[0u8; SUPERBLOCK_LEN]);
    let mut offsets = Vec::with_capacity(n);
    let mut pos = SUPERBLOCK_LEN as u64;
    for image in &images {
        offsets.push(pos);
        out.extend_from_slice(image);
        pos += image.len() as u64;
    }
    sb.frame_count = n as u64;
    sb.total_bits_per_channel = container.sb.total_bits_per_channel;
    sb.index_offset = pos;
    for offset in offsets {
        out.extend_from_slice(&offset.to_le_bytes());
    }

    let mut b = [0u8; SUPERBLOCK_LEN];
    b[0..4].copy_from_slice(MAGIC);
    b[4..6].copy_from_slice(&sb.version_major.to_le_bytes());
    b[6..8].copy_from_slice(&sb.version_minor.to_le_bytes());
    b[8..12].copy_from_slice(&sb.flags.to_le_bytes());
    b[12..16].copy_from_slice(&sb.sample_rate_hz.to_le_bytes());
    b[16] = sb.channels;
    b[17] = sb.bit_order;
    b[18] = sb.tier;
    b[19] = sb.channel_layout;
    b[20..24].copy_from_slice(&sb.payload_bytes.to_le_bytes());
    b[24..32].copy_from_slice(&sb.frame_count.to_le_bytes());
    b[32..40].copy_from_slice(&sb.total_bits_per_channel.to_le_bytes());
    b[40..48].copy_from_slice(&sb.index_offset.to_le_bytes());
    b[52..60].copy_from_slice(&0u64.to_le_bytes());
    b[63] = sb.context_k;
    let crc = superblock_crc(&b);
    b[48..52].copy_from_slice(&crc.to_le_bytes());
    out[0..SUPERBLOCK_LEN].copy_from_slice(&b);
    out
}

fn superblock_bytes(sb: &Superblock) -> [u8; SUPERBLOCK_LEN] {
    let mut b = [0u8; SUPERBLOCK_LEN];
    b[0..4].copy_from_slice(MAGIC);
    b[4..6].copy_from_slice(&sb.version_major.to_le_bytes());
    b[6..8].copy_from_slice(&sb.version_minor.to_le_bytes());
    b[8..12].copy_from_slice(&sb.flags.to_le_bytes());
    b[12..16].copy_from_slice(&sb.sample_rate_hz.to_le_bytes());
    b[16] = sb.channels;
    b[17] = sb.bit_order;
    b[18] = sb.tier;
    b[19] = sb.channel_layout;
    b[20..24].copy_from_slice(&sb.payload_bytes.to_le_bytes());
    b[24..32].copy_from_slice(&sb.frame_count.to_le_bytes());
    b[32..40].copy_from_slice(&sb.total_bits_per_channel.to_le_bytes());
    b[40..48].copy_from_slice(&sb.index_offset.to_le_bytes());
    b[52..60].copy_from_slice(&0u64.to_le_bytes());
    b[63] = sb.context_k;
    let crc = superblock_crc(&b);
    b[48..52].copy_from_slice(&crc.to_le_bytes());
    b
}

/// Encode every frame with `jobs` workers pulling indices from one atomic
/// cursor. Frame cost is data-dependent (fit and coding both vary with
/// density), so a static split leaves workers idle at the tail of each batch;
/// this scheduler measured 55.2 -> 50.5 s at six jobs. Results are written
/// back by index, so frame order — and the bytes — cannot move.
fn encode_frames_dynamic(
    frames: &[Frame],
    sb: &Superblock,
    wide: bool,
    lsb: bool,
    jobs: usize,
    stride: usize,
) -> Vec<Vec<u8>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let n = frames.len();
    let workers = jobs.max(1).min(n);
    let cursor = AtomicUsize::new(0);
    let parts: Vec<Vec<(usize, Vec<u8>)>> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let cursor = &cursor;
            handles.push(scope.spawn(move || {
                let mut scratch = PackScratch::new();
                let mut done = Vec::new();
                loop {
                    let i = cursor.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    done.push((
                        i,
                        fast_frame_image(sb, &frames[i], wide, lsb, stride, &mut scratch),
                    ));
                }
                done
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("encode worker panicked"))
            .collect()
    });
    let mut slots: Vec<Option<Vec<u8>>> = (0..n).map(|_| None).collect();
    for part in parts {
        for (i, image) in part {
            slots[i] = Some(image);
        }
    }
    slots
        .into_iter()
        .map(|v| v.expect("frame was not encoded"))
        .collect()
}

fn encode_batch(
    batch: &[Frame],
    sb: &Superblock,
    wide: bool,
    lsb: bool,
    jobs: usize,
    stride: usize,
) -> Vec<Vec<u8>> {
    if jobs <= 1 || batch.len() < 2 {
        let mut scratch = PackScratch::new();
        return batch
            .iter()
            .map(|f| fast_frame_image(sb, f, wide, lsb, stride, &mut scratch))
            .collect();
    }
    encode_frames_dynamic(batch, sb, wide, lsb, jobs, stride)
}

/// Bounded streaming encoder: at most `batch_cap` source frames and their
/// encoded images are resident, regardless of the master's length.  Frames are
/// written strictly in order.
pub fn encode_fir_streaming(
    dsf_path: &str,
    out_path: &str,
    jobs: usize,
    frame_bytes: usize,
) -> Result<StreamStats, String> {
    encode_fir_streaming_controlled(
        dsf_path,
        out_path,
        jobs,
        frame_bytes,
        PROBS_STRIDE,
        None,
        None,
        false,
    )
}

/// [`encode_fir_streaming`] that verifies the written archive *before* it
/// replaces `out_path`.
///
/// The CLI used to encode, rename, and only then verify, so a failed check left
/// the corrupt archive live and the previous file gone.
pub fn encode_fir_streaming_verified(
    dsf_path: &str,
    out_path: &str,
    jobs: usize,
    frame_bytes: usize,
    stride: usize,
) -> Result<StreamStats, String> {
    encode_fir_streaming_controlled(
        dsf_path,
        out_path,
        jobs,
        frame_bytes,
        stride,
        None,
        None,
        true,
    )
}

/// [`encode_fir_streaming`] with an explicit probability-sampling stride.
pub fn encode_fir_streaming_with_stride(
    dsf_path: &str,
    out_path: &str,
    jobs: usize,
    frame_bytes: usize,
    stride: usize,
) -> Result<StreamStats, String> {
    encode_fir_streaming_controlled(
        dsf_path,
        out_path,
        jobs,
        frame_bytes,
        stride,
        None,
        None,
        false,
    )
}

/// Rename `tmp` over `dst`, removing `dst` first on Windows, where
/// `std::fs::rename` fails if the target exists. The CLI already had this
/// fallback; the streaming encoder did not, so overwriting an existing `.ldsa`
/// on Windows failed and the finished temp file was deleted.
fn replace_file(tmp: &str, dst: &str) -> std::io::Result<()> {
    match std::fs::rename(tmp, dst) {
        Ok(()) => Ok(()),
        Err(first) => {
            #[cfg(windows)]
            if std::path::Path::new(dst).exists() {
                std::fs::remove_file(dst)?;
                return std::fs::rename(tmp, dst);
            }
            Err(first)
        }
    }
}

/// Same as [`encode_fir_streaming`], with a progress callback, cancellation
/// and an explicit probability-sampling stride.
/// The output is written to `OUT.<pid>.<nanos>.tmp` and renamed only on success.
pub fn encode_fir_streaming_controlled(
    dsf_path: &str,
    out_path: &str,
    jobs: usize,
    frame_bytes: usize,
    stride: usize,
    mut progress: Option<&mut dyn FnMut(EncodeProgress)>,
    cancel: Option<&AtomicBool>,
    verify_before_rename: bool,
) -> Result<StreamStats, String> {
    let same_file = match (
        std::fs::canonicalize(dsf_path),
        std::fs::canonicalize(out_path),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => dsf_path == out_path,
    };
    if same_file {
        return Err("refusing to overwrite the source file".into());
    }
    let final_path = out_path.to_string();
    let tmp_path = format!(
        "{out_path}.{}.{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let _ = std::fs::remove_file(&tmp_path);
    let result = (|| -> Result<StreamStats, String> {
        let out_path = tmp_path.as_str();
        if frame_bytes == 0 || !frame_bytes.is_multiple_of(4096) || frame_bytes > 65_536 {
            return Err(format!(
                "frame size {frame_bytes} is not a multiple of 4096 in 4096..=65536"
            ));
        }
        let jobs = jobs.max(1);
        let t = std::time::Instant::now();
        let mut src = DsfStream::open(dsf_path)?;
        let ch = src.channels;
        let pb = frame_bytes;
        let wide = pb.saturating_add(ldsa_core::format::FIR_CHANNEL_PREFIX) > u16::MAX as usize;
        let lsb = src.bit_order == 0;
        let default_layout = ldsa_core::dsf::default_channel_type(ch).unwrap_or(0) as u8;
        let channel_layout = if src.channel_type as u8 != default_layout {
            src.channel_type as u8
        } else {
            0
        };
        let mut sb = Superblock {
            version_major: VERSION_MAJOR,
            version_minor: VERSION_MINOR,
            flags: FLAG_PAYLOAD_CODEC | FLAG_FIR,
            sample_rate_hz: src.rate,
            channels: ch as u8,
            channel_layout,
            bit_order: src.bit_order,
            tier: 0,
            payload_bytes: pb as u32,
            frame_count: 0,
            total_bits_per_channel: src.bits_per_channel,
            index_offset: 0,
            context_k: 0,
        };
        if wide {
            sb.flags |= FLAG_BLOB_LEN32;
        }

        let mut out = BufWriter::with_capacity(
            1 << 20,
            std::fs::File::create(out_path).map_err(|e| format!("{out_path}: {e}"))?,
        );
        out.write_all(&[0u8; SUPERBLOCK_LEN])
            .map_err(|e| e.to_string())?;
        let mut pos = SUPERBLOCK_LEN as u64;
        let mut offsets: Vec<u64> = Vec::new();
        let mut batch: Vec<Frame> = Vec::new();
        let mut disp = vec![0i32; ch];
        let mut idx = 0u32;
        let mut frames = 0u64;
        let hash_bits = src.bits_per_channel;
        let hash_order = src.bit_order;
        let batch_cap = (2 * 1024 * 1024 / (pb * ch)).clamp(1, 64).max(jobs * 2);
        let (hash_tx, hash_rx) = std::sync::mpsc::sync_channel::<Vec<Vec<u8>>>(batch_cap.max(2));
        let hash_thread = std::thread::spawn(move || {
            let mut h = AudioHasher::new(hash_bits, ch, hash_order);
            while let Ok(p) = hash_rx.recv() {
                h.push_frame(&p);
            }
            h.finish()
        });

        while let Some(payload) = src.next_frame(pb)? {
            if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                return Err("cancelled".into());
            }
            hash_tx
                .send(payload.clone())
                .map_err(|_| "hash thread stopped")?;
            let fr = Frame {
                index: idx,
                entry_disparity: disp.clone(),
                payload,
            };
            for c in 0..ch {
                disp[c] = disp[c].wrapping_add(disparity(&fr.payload[c]));
            }
            idx = idx.wrapping_add(1);
            frames += 1;
            if let Some(cb) = progress.as_mut() {
                (**cb)(EncodeProgress {
                    frames,
                    bytes_written: pos,
                });
            }
            batch.push(fr);
            if batch.len() == batch_cap {
                if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                    return Err("cancelled".into());
                }
                let images = encode_batch(&batch, &sb, wide, lsb, jobs, stride);
                for image in images {
                    offsets.push(pos);
                    out.write_all(&image).map_err(|e| e.to_string())?;
                    pos += image.len() as u64;
                }
                batch.clear();
                if let Some(cb) = progress.as_mut() {
                    (**cb)(EncodeProgress {
                        frames,
                        bytes_written: pos,
                    });
                }
            }
        }
        if !batch.is_empty() {
            let images = encode_batch(&batch, &sb, wide, lsb, jobs, stride);
            for image in images {
                offsets.push(pos);
                out.write_all(&image).map_err(|e| e.to_string())?;
                pos += image.len() as u64;
            }
            if let Some(cb) = progress.as_mut() {
                (**cb)(EncodeProgress {
                    frames,
                    bytes_written: pos,
                });
            }
        }
        if frames == 0 {
            return Err("DSF file holds no frames".into());
        }
        sb.frame_count = frames;
        sb.index_offset = pos;
        for offset in offsets {
            out.write_all(&offset.to_le_bytes())
                .map_err(|e| e.to_string())?;
        }
        out.flush().map_err(|e| e.to_string())?;
        let mut f = out.into_inner().map_err(|e| e.to_string())?;
        let b = superblock_bytes(&sb);
        f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        f.write_all(&b).map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        drop(f);

        drop(hash_tx);
        let digest = hash_thread.join().map_err(|_| "hash thread panicked")?;
        ldsa_core::format::attach_chunk_file(out_path, *HASH_FOURCC, &chunk_body(&digest))?;
        // The tag is streamed from the source DSF: it was never read into this
        // process, so peak RSS does not scale with artwork size.
        if let Some((offset, len)) = read_dsf_tag_range(dsf_path)? {
            ldsa_core::format::attach_metadata_file_source(
                out_path,
                ldsa_core::format::TagSource::FileRange {
                    path: std::path::PathBuf::from(dsf_path),
                    offset,
                    len,
                },
            )?;
        }
        let bytes = std::fs::metadata(out_path)
            .map_err(|e| e.to_string())?
            .len();
        Ok(StreamStats {
            frames,
            bytes,
            seconds: t.elapsed().as_secs_f64(),
        })
    })();
    let stats = match result {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e);
        }
    };
    if verify_before_rename {
        if let Err(e) = verify_stream_parallel(dsf_path, &tmp_path, jobs) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("verify: {e}"));
        }
    }
    if let Err(e) = replace_file(&tmp_path, &final_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("{final_path}: rename: {e}"));
    }
    let bytes = std::fs::metadata(&final_path)
        .map_err(|e| e.to_string())?
        .len();
    Ok(StreamStats { bytes, ..stats })
}

/// Offset and length of a DSF's trailing tag, without reading it. The encoder
/// streams it from the source when attaching, so the tag is never resident.
///
/// Delegates to `ldsa_core::dsf::tag_range`: this crate used to carry its own
/// copy that only checked the upper bound, so `metadata_offset = 1` was accepted
/// here while the core rejected it and the encoder copied the whole master in
/// as "artwork".
pub fn read_dsf_tag_range(path: &str) -> Result<Option<(u64, u64)>, String> {
    ldsa_core::dsf::tag_range(path)
}

/// Read the whole trailing DSF tag. Returns an empty vector when the file has
/// no tag; prefer [`read_dsf_tag_range`] when the tag can stay on disk.
pub fn read_dsf_tag(path: &str) -> Result<Vec<u8>, String> {
    let (at, len) = match read_dsf_tag_range(path)? {
        Some(range) => range,
        None => return Ok(Vec::new()),
    };
    let mut f = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut buf =
        vec![0u8; usize::try_from(len).map_err(|_| "DSF tag length does not fit this platform")?];
    f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
    f.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

/// One verifier worker: decode a contiguous frame range from its own file
/// handle and send `(header index, payload)` in order.
fn verify_worker(
    output: &str,
    sb: Superblock,
    layout: FrameLayout,
    start: u64,
    end: u64,
    tx: std::sync::mpsc::SyncSender<VerifyItem>,
) {
    let f = match std::fs::File::open(output) {
        Ok(f) => f,
        Err(e) => {
            let _ = tx.send(Err((start, e.to_string())));
            return;
        }
    };
    let mut reader = match FrameReader::new(BufReader::new(f), sb, None, layout) {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(Err((start, e.to_string())));
            return;
        }
    };
    if let Err(e) = reader.seek_to(start) {
        let _ = tx.send(Err((start, e.to_string())));
        return;
    }
    for k in start..end {
        match reader.next() {
            Some(Ok(frame)) => {
                if tx.send(Ok((frame.index as u64, frame.payload))).is_err() {
                    return;
                }
            }
            Some(Err(e)) => {
                let _ = tx.send(Err((k, e.to_string())));
                return;
            }
            None => {
                let _ = tx.send(Err((k, "output ends early".into())));
                return;
            }
        }
    }
}

/// Verify an `ldsa-fast` output without loading it: frame CRC, payload equality
/// against a streaming `DsfStream`, and the canonical `HASH` chunk.
pub fn verify_stream(input: &str, output: &str) -> Result<(), String> {
    verify_stream_parallel(input, output, 1)
}

/// Check the parts of the container that frame comparison cannot see: the
/// source tag, the `LEND` footer, and (below) the superblock metadata.
fn verify_output_tail(
    input: &str,
    output: &str,
    f: &mut std::fs::File,
    len: u64,
    sb: &Superblock,
) -> Result<(), String> {
    let src_tag = read_dsf_tag(input)?;
    let out_tag = ldsa_core::format::read_chunk_file(output, *ldsa_core::format::META_FOURCC)?
        .unwrap_or_default();
    if src_tag != out_tag {
        return Err(format!(
            "output metadata differs from the source ({} vs {} bytes)",
            out_tag.len(),
            src_tag.len()
        ));
    }
    if sb.flags & FLAG_FOOTER == 0 {
        return Ok(());
    }
    let at = len
        .checked_sub(32)
        .ok_or("footer flag set but the file is too short")?;
    if at < SUPERBLOCK_LEN as u64 {
        return Err("footer flag set but the file is too short".into());
    }
    f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
    let mut foot = [0u8; 32];
    f.read_exact(&mut foot).map_err(|e| e.to_string())?;
    if &foot[0..4] != b"LEND" {
        return Err("footer magic missing".into());
    }
    if foot[28..32] != [0u8; 4] {
        return Err("footer reserved bytes are not zero".into());
    }
    if u64::from_le_bytes(foot[4..12].try_into().unwrap()) != sb.frame_count {
        return Err("footer frame count differs from the header".into());
    }
    if u64::from_le_bytes(foot[12..20].try_into().unwrap()) != sb.total_bits_per_channel {
        return Err("footer bit count differs from the header".into());
    }
    let want = u64::from_le_bytes(foot[20..28].try_into().unwrap());
    let mut crc = ldsa_core::format::Crc64::new();
    f.seek(SeekFrom::Start(SUPERBLOCK_LEN as u64))
        .map_err(|e| e.to_string())?;
    let mut left = at - SUPERBLOCK_LEN as u64;
    let mut buf = vec![0u8; 1 << 20];
    while left > 0 {
        let n = left.min(buf.len() as u64) as usize;
        f.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
        crc.update(&buf[..n]);
        left -= n as u64;
    }
    if crc.finish() != want {
        return Err("footer stream digest mismatch".into());
    }
    Ok(())
}

/// [`verify_stream`] with the archive frames decoded on `threads` workers.
/// Each worker owns a contiguous frame range and its own `FrameReader`; the
/// collector reads the source in order and compares, so memory stays bounded.
pub fn verify_stream_parallel(input: &str, output: &str, threads: usize) -> Result<(), String> {
    let threads = threads.clamp(1, 64);
    let mut f = std::fs::File::open(output).map_err(|e| format!("{output}: {e}"))?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut head = [0u8; 64];
    f.read_exact(&mut head).map_err(|e| e.to_string())?;
    let sb = ldsa_core::format::decode_header(&head)?;
    verify_output_tail(input, output, &mut f, len, &sb)?;
    let footer = sb.flags & ldsa_core::format::FLAG_FOOTER != 0;
    let ext_at = if sb.flags & ldsa_core::format::FLAG_EXTENSIONS != 0 {
        Some(u64::from_le_bytes(head[52..60].try_into().unwrap()))
    } else {
        None
    };
    let mut index = Vec::new();
    if ldsa_core::format::is_compressed(&sb) {
        let bytes = sb
            .frame_count
            .checked_mul(8)
            .ok_or("frame index size overflows")?;
        if sb
            .index_offset
            .checked_add(bytes)
            .map(|n| n > len)
            .unwrap_or(true)
        {
            return Err("frame index runs past the file".into());
        }
        f.seek(SeekFrom::Start(sb.index_offset))
            .map_err(|e| e.to_string())?;
        let mut raw = vec![
            0u8;
            usize::try_from(bytes)
                .map_err(|_| "frame index does not fit this platform")?
        ];
        f.read_exact(&mut raw).map_err(|e| e.to_string())?;
        index = raw
            .chunks_exact(8)
            .map(|c| u64::from_le_bytes(c.try_into().unwrap()))
            .collect();
    }
    if sb.flags & ldsa_core::format::FLAG_PRIORS != 0 {
        return Err("fast verification does not carry a PRIO table".into());
    }
    let layout = FrameLayout::from_parts(len, &sb, ext_at, &index).map_err(|e| e.to_string())?;
    let mut src = DsfStream::open(input)?;
    let expected_layout = {
        let default = ldsa_core::dsf::default_channel_type(src.channels).unwrap_or(0) as u8;
        if src.channel_type as u8 != default {
            src.channel_type as u8
        } else {
            0
        }
    };
    if src.rate != sb.sample_rate_hz {
        return Err(format!(
            "output sample rate {} differs from the source {}",
            sb.sample_rate_hz, src.rate
        ));
    }
    if src.channels as u8 != sb.channels {
        return Err(format!(
            "output has {} channels, source has {}",
            sb.channels, src.channels
        ));
    }
    if src.bit_order != sb.bit_order {
        return Err("output bit order differs from the source".into());
    }
    if src.bits_per_channel != sb.total_bits_per_channel {
        return Err(format!(
            "output records {} bits, source has {}",
            sb.total_bits_per_channel, src.bits_per_channel
        ));
    }
    if expected_layout != sb.channel_layout {
        return Err(format!(
            "output layout {} differs from the source {}",
            sb.channel_layout, expected_layout
        ));
    }
    let pb = sb.payload_bytes as usize;
    let mut hasher = AudioHasher::new(src.bits_per_channel, src.channels, src.bit_order);

    if threads == 1 {
        let mut reader = FrameReader::new(BufReader::new(f), sb.clone(), None, layout)
            .map_err(|e| e.to_string())?;
        let mut n = 0u64;
        while let Some(payload) = src.next_frame(pb)? {
            hasher.push_frame(&payload);
            let got = reader
                .next()
                .ok_or_else(|| format!("output ends at frame {n}"))?
                .map_err(|e| format!("frame {n}: {e}"))?;
            if u64::from(got.index) != n || got.payload != payload {
                return Err(format!("frame {n} payload differs"));
            }
            n += 1;
        }
        if reader.next().is_some() {
            return Err("output has frames the source does not".into());
        }
    } else {
        drop(f);
        let frame_count = sb.frame_count;
        let chunk = frame_count.div_ceil(threads as u64);
        std::thread::scope(|scope| -> Result<(), String> {
            let mut workers: Vec<(std::sync::mpsc::Receiver<VerifyItem>, u64, u64)> =
                Vec::with_capacity(threads);
            for t in 0..threads {
                let start = t as u64 * chunk;
                let end = ((t as u64 + 1) * chunk).min(frame_count);
                if start >= end {
                    continue;
                }
                let (tx, rx) = std::sync::mpsc::sync_channel::<VerifyItem>(2);
                let out = output.to_string();
                let sb = sb.clone();
                let layout = layout.clone();
                scope.spawn(move || verify_worker(&out, sb, layout, start, end, tx));
                workers.push((rx, start, end));
            }
            for (rx, start, end) in workers {
                for k in start..end {
                    let item = rx
                        .recv()
                        .map_err(|_| format!("verifier stopped at frame {k}"))?;
                    let (idx, payload) = match item {
                        Ok(v) => v,
                        Err((k, e)) => return Err(format!("frame {k}: {e}")),
                    };
                    if idx != k {
                        return Err(format!("frame {k}: worker returned {idx}"));
                    }
                    let src_payload = src.next_frame(pb)?.ok_or_else(|| {
                        format!("output has frames the source does not (frame {k})")
                    })?;
                    hasher.push_frame(&src_payload);
                    if payload != src_payload {
                        return Err(format!("frame {k} payload differs"));
                    }
                }
            }
            if src.next_frame(pb)?.is_some() {
                return Err("source has frames the output does not".into());
            }
            Ok(())
        })?;
    }

    let digest = hasher.finish();
    let ext_at = ext_at.ok_or("output has no extension block for HASH")?;
    // Bound the tail before allocating: `ext_at` is a file field, and reading to
    // EOF from it pulled a whole multi-gigabyte archive into RAM.
    let tail_len = len
        .checked_sub(ext_at)
        .ok_or("extension pointer is past the end of the file")?;
    let cap = 12u64
        + ldsa_core::format::EXT_MAX as u64
        + if footer {
            ldsa_core::format::FOOTER_LEN as u64
        } else {
            0
        };
    if tail_len > cap {
        return Err(format!(
            "extension tail is {tail_len} bytes; the spec caps it at {cap}"
        ));
    }
    let mut f = std::fs::File::open(output).map_err(|e| format!("{output}: {e}"))?;
    f.seek(SeekFrom::Start(ext_at)).map_err(|e| e.to_string())?;
    let mut tail = Vec::new();
    (&mut f)
        .take(cap)
        .read_to_end(&mut tail)
        .map_err(|e| e.to_string())?;
    let want = chunk_body(&digest);
    let got = ldsa_core::format::each_chunk(&tail, footer)?
        .into_iter()
        .find(|(fc, _)| fc == HASH_FOURCC)
        .map(|(_, body)| body.to_vec())
        .ok_or("output has no HASH chunk")?;
    if got != want {
        return Err("canonical HASH differs".into());
    }
    Ok(())
}
