//! Parallel read paths for `ldsa-fast audit` and `ldsa-fast unpack`.
//!
//! Both commands are decode-bound: the scalar core decodes about 12–13 MB/s of
//! payload, and `audit` then hashes the decoded master at up to 268 MB/s. Six
//! decoding workers therefore stay ahead of the single ordered hasher, and the
//! same shape works for `unpack`, where the single consumer writes DSF blocks
//! in order. Measured on four DSD64 tracks (637 MB): 12.7 MB/s with one worker,
//! 62–69 MB/s with six.
//!
//! This lives in the GPL-3.0 accelerated crate, not in `ldsa-core` or the
//! reference CLI: the permissive tier is scalar and single-threaded on purpose,
//! and threaded decode is part of the paid tier's value. The format preamble
//! (`plan_file`), the framing walk (`FrameLayout`) and the decoder
//! (`decode_frame_image_into`) all come from `ldsa-core`, so there is exactly
//! one implementation of each.
//!
//! Ordering: workers finish out of order, the collector buffers results in a
//! `BTreeMap` keyed by frame index and only ever feeds the hasher or the DSF
//! writer the next frame. A credit channel bounds the reader to `4 * threads`
//! frames ahead of the collector: the reader takes one credit per frame it
//! pushes and the collector returns one per frame it yields, so `pending` is
//! O(threads), not O(file).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;

use ldsa_core::canonical::AudioHasher;
use ldsa_core::format::{self, Frame, Priors, Superblock, TagSource};
use ldsa_core::frame::{
    decode_frame_image_into, decode_frame_image_into_canonical, decode_frame_image_pair_into,
    decode_frame_image_pair_into_canonical, FrameLayout,
};
use ldsa_core::stream::{frame_span, plan_file, StreamPlan};

pub struct AuditReport {
    pub sb: Superblock,
    pub frames: u64,
    pub bad: u64,
    pub first_bad: Option<u64>,
    pub want: Option<[u8; 32]>,
    pub got: Option<[u8; 32]>,
}

struct Job {
    seq: u64,
    image: Vec<u8>,
}

pub(crate) enum Got {
    Ok { seq: u64, payload: Vec<Vec<u8>> },
    Err { seq: u64, msg: String },
}

/// Ordered frame stream from the pipeline.
///
/// Dropping it closes the channels and joins the reader thread, so an early
/// `Err` in a caller can never leave a background thread holding the archive
/// open. That matters on Windows, which cannot delete or rename a file another
/// handle still has open — `--verify` removes its temp file right after a
/// failed comparison.
pub(crate) struct Frames {
    iter: Option<Box<dyn FnMut() -> Option<Got>>>,
    reader: Option<thread::JoinHandle<Result<(), String>>>,
    done: bool,
}

impl Frames {
    pub(crate) fn next(&mut self) -> Option<Got> {
        if self.done {
            return None;
        }
        if let Some(item) = self.iter.as_mut().and_then(|f| f()) {
            return Some(item);
        }
        self.done = true;
        // The collector saw `done_rx` close; a reader error is only visible on
        // join, so surface it as the same sentinel the old closure used. A
        // panicking reader must also surface: swallowing it would end the
        // stream early and let a truncated archive pass as clean.
        if let Some(h) = self.reader.take() {
            return match h.join() {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(Got::Err {
                    seq: u64::MAX,
                    msg: e,
                }),
                Err(_) => Some(Got::Err {
                    seq: u64::MAX,
                    msg: "reader thread panicked".into(),
                }),
            };
        }
        None
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        // Close the channels first: dropping the iterator releases `done_rx`
        // and the credit sender, which unblocks the workers and the reader.
        self.iter = None;
        if let Some(h) = self.reader.take() {
            let _ = h.join();
        }
    }
}

/// A unique sibling of `out`. The writer goes here and is renamed only once it
/// is complete, so a failed decode never touches an existing file at `out`.
fn temp_output(out: &str) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{out}.{}.{nanos}.tmp", std::process::id())
}

fn commit(tmp: &str, out: &str) -> Result<(), String> {
    match std::fs::rename(tmp, out) {
        Ok(()) => Ok(()),
        Err(first) => {
            // Windows cannot rename over an existing file. The temp is already
            // complete, so replacing the destination is safe there and only
            // there; on Unix this branch is dead.
            #[cfg(windows)]
            if std::path::Path::new(out).exists() {
                if let Err(e) = std::fs::remove_file(out) {
                    let _ = std::fs::remove_file(tmp);
                    return Err(format!("{out}: {e}"));
                }
                return std::fs::rename(tmp, out).map_err(|e| {
                    let _ = std::fs::remove_file(tmp);
                    format!("{out}: {e}")
                });
            }
            let _ = std::fs::remove_file(tmp);
            Err(format!("{out}: {first}"))
        }
    }
}

fn same_file(a: &str, b: &str) -> bool {
    use std::path::Path;
    let (pa, pb) = (Path::new(a), Path::new(b));
    if pa == pb {
        return true;
    }
    match (pa.canonicalize(), pb.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn reader(
    path: String,
    layout: FrameLayout,
    sb: Arc<Superblock>,
    tx: SyncSender<Job>,
    cred: Receiver<()>,
) -> Result<(), String> {
    let mut f = File::open(&path).map_err(|e| format!("{path}: {e}"))?;
    let count = layout.frame_count();
    // An index is attacker-supplied data: never size a buffer from it before
    // checking it against what one frame is physically able to hold.
    let max_len = format::max_frame_body_len(&sb)
        .saturating_add(format::header_len(sb.channels as usize))
        .saturating_add(31);
    for k in 0..count {
        let (start, end) = frame_span(&layout, k)
            .ok_or_else(|| format!("frame {k} has no offset in the layout"))?;
        let len = usize::try_from(end.saturating_sub(start))
            .map_err(|_| format!("frame {k} length does not fit usize"))?;
        if len > max_len {
            return Err(format!(
                "frame {k} claims {len} bytes; a frame can hold at most {max_len}"
            ));
        }
        let mut image = vec![0u8; len];
        f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
        f.read_exact(&mut image)
            .map_err(|e| format!("{path}: frame {k}: {e}"))?;
        if cred.recv().is_err() {
            break;
        }
        if tx.send(Job { seq: k, image }).is_err() {
            break;
        }
    }
    Ok(())
}

/// Validate a decoded frame's self-declared index and hand it to the collector.
/// `false` means the collector went away and the worker should stop.
fn send_ok(frame: &mut Frame, seq: u64, done: &SyncSender<Got>) -> bool {
    // The header carries its own index. Trusting it let a frame claim any
    // position, so a swapped or tampered index still audited CLEAN.
    if u64::from(frame.index) != seq {
        let _ = done.send(Got::Err {
            seq,
            msg: format!(
                "frame at offset {} says index {}, but it is sequence {seq}",
                seq, frame.index
            ),
        });
        return true;
    }
    let payload = std::mem::take(&mut frame.payload);
    done.send(Got::Ok { seq, payload }).is_ok()
}

/// Decode and report one frame image. `false` means stop (channel closed).
#[allow(clippy::too_many_arguments)]
fn decode_one(
    image: &[u8],
    seq: u64,
    sb: &Superblock,
    priors: Option<&Priors>,
    hcrc: &mut Vec<u8>,
    frame: &mut Frame,
    done: &SyncSender<Got>,
    canonical: bool,
) -> bool {
    let decoded = if canonical {
        decode_frame_image_into_canonical(image, sb, priors, hcrc, frame)
    } else {
        decode_frame_image_into(image, sb, priors, hcrc, frame)
    };
    match decoded {
        Ok(()) => send_ok(frame, seq, done),
        Err(msg) => {
            let _ = done.send(Got::Err {
                seq,
                msg: format!("frame {seq}: {msg}"),
            });
            true
        }
    }
}

fn workers(
    n: usize,
    sb: Arc<Superblock>,
    priors: Arc<Option<Priors>>,
    jobs: Arc<Mutex<Receiver<Job>>>,
    done: SyncSender<Got>,
    canonical: bool,
) {
    let ch = sb.channels as usize;
    for _ in 0..n {
        let sb = Arc::clone(&sb);
        let priors = Arc::clone(&priors);
        let jobs = Arc::clone(&jobs);
        let done = done.clone();
        thread::spawn(move || {
            let pr: Option<&Priors> = priors.as_ref().as_ref();
            let mut frame = Frame {
                index: 0,
                entry_disparity: vec![0; ch],
                payload: vec![Vec::new(); ch],
            };
            let mut mate = Frame {
                index: 0,
                entry_disparity: vec![0; ch],
                payload: vec![Vec::new(); ch],
            };
            let mut hcrc = Vec::new();
            loop {
                // Take one job, then one more only if it is already queued.
                // Pairing two queued frames lets a stereo archive decode four
                // tag-2 chains in one loop; waiting for a second job would
                // idle the worker at the end of the file and on a slow reader.
                let (job, second) = match jobs.lock() {
                    Ok(rx) => {
                        let first = rx.recv();
                        let second = if first.is_ok() {
                            rx.try_recv().ok()
                        } else {
                            None
                        };
                        (first, second)
                    }
                    Err(_) => break,
                };
                let job = match job {
                    Ok(j) => j,
                    Err(_) => break,
                };
                if let Some(second) = second {
                    // The quad path covers stereo FIR frames whose channels
                    // all used tag 2. Anything else (mono, multichannel, a
                    // tag-0/1 fallback channel) fails this call and is decoded
                    // one frame at a time below, which is where the fallback
                    // rules already live.
                    let paired = if canonical {
                        decode_frame_image_pair_into_canonical(
                            &job.image,
                            &second.image,
                            &sb,
                            pr,
                            &mut hcrc,
                            &mut frame,
                            &mut mate,
                        )
                    } else {
                        decode_frame_image_pair_into(
                            &job.image,
                            &second.image,
                            &sb,
                            pr,
                            &mut hcrc,
                            &mut frame,
                            &mut mate,
                        )
                    };
                    if paired.is_ok() {
                        if !send_ok(&mut frame, job.seq, &done) {
                            break;
                        }
                        if !send_ok(&mut mate, second.seq, &done) {
                            break;
                        }
                        continue;
                    }
                    if !decode_one(
                        &job.image, job.seq, &sb, pr, &mut hcrc, &mut frame, &done, canonical,
                    ) {
                        break;
                    }
                    if !decode_one(
                        &second.image,
                        second.seq,
                        &sb,
                        pr,
                        &mut hcrc,
                        &mut mate,
                        &done,
                        canonical,
                    ) {
                        break;
                    }
                    continue;
                }
                if !decode_one(
                    &job.image, job.seq, &sb, pr, &mut hcrc, &mut frame, &done, canonical,
                ) {
                    break;
                }
            }
        });
    }
}

/// Build the pipeline for one file. Returns the plan (the caller needs the
/// superblock) plus the ordered stream of decoded payloads.
pub(crate) fn pipeline(
    path: &str,
    threads: usize,
    canonical: bool,
) -> Result<(StreamPlan, Frames), String> {
    let plan = plan_file(path)?;
    let threads = threads.clamp(1, 64);
    let (job_tx, job_rx) = sync_channel::<Job>(threads * 2);
    let (done_tx, done_rx) = sync_channel::<Got>(threads * 2);
    // Credit window: bounds frames in flight independently of the two queues.
    // Fill it before the reader starts; each yielded frame returns one credit.
    let (cred_tx, cred_rx) = sync_channel::<()>(threads * 4);
    for _ in 0..threads * 4 {
        cred_tx
            .send(())
            .expect("a fresh credit channel has room for its window");
    }
    let layout = plan.layout.clone();
    let read_path = path.to_string();
    let sb = Arc::new(plan.sb.clone());
    let reader_sb = Arc::clone(&sb);
    let reader = thread::spawn(move || reader(read_path, layout, reader_sb, job_tx, cred_rx));
    let priors = Arc::new(plan.priors.clone());
    workers(
        threads,
        sb,
        priors,
        Arc::new(Mutex::new(job_rx)),
        done_tx,
        canonical,
    );

    // Reorder and hand frames out in order. The reader is joined when its
    // channel closes; a reader error surfaces through the same iterator.
    //
    // The reader only pushes a frame when it holds a credit, and the collector
    // returns one credit for every frame it yields. Combined with the two
    // `2 * threads` queues, that bounds frames in flight to `4 * threads` plus
    // the workers; `pending` is O(threads), not O(file). The earlier
    // argument that the FIFO queues alone were enough was wrong: a worker that
    // is still executing frame 0 does not block on `done_tx`, so the reader can
    // run to EOF while the collector buffers every completed frame ahead of it.
    let mut pending: BTreeMap<u64, Vec<Vec<u8>>> = BTreeMap::new();
    let mut bad: BTreeMap<u64, String> = BTreeMap::new();
    let mut next = 0u64;
    let iter = move || loop {
        if let Some(payload) = pending.remove(&next) {
            let seq = next;
            next += 1;
            let _ = cred_tx.try_send(());
            return Some(Got::Ok { seq, payload });
        }
        if let Some(msg) = bad.remove(&next) {
            let seq = next;
            next += 1;
            let _ = cred_tx.try_send(());
            return Some(Got::Err { seq, msg });
        }
        match done_rx.recv() {
            Ok(Got::Ok { seq, payload }) => {
                if seq == next {
                    next += 1;
                    let _ = cred_tx.try_send(());
                    return Some(Got::Ok { seq, payload });
                }
                pending.insert(seq, payload);
            }
            Ok(Got::Err { seq, msg }) => {
                if seq == next {
                    next += 1;
                    let _ = cred_tx.try_send(());
                    return Some(Got::Err { seq, msg });
                }
                bad.insert(seq, msg);
            }
            // The reader error, if any, surfaces in `Frames::next` on join.
            Err(_) => return None,
        }
    };
    Ok((
        plan,
        Frames {
            iter: Some(Box::new(iter)),
            reader: Some(reader),
            done: false,
        },
    ))
}

pub fn audit(path: &str, threads: usize) -> Result<AuditReport, String> {
    let (plan, mut stream) = pipeline(path, threads, true)?;
    let ch = plan.sb.channels as usize;
    let mut hasher = AudioHasher::new_canonical(plan.sb.total_bits_per_channel, ch);
    let mut frames = 0u64;
    let mut bad = 0u64;
    let mut first_bad = None;
    while let Some(got) = stream.next() {
        match got {
            Got::Ok { payload, .. } => {
                frames += 1;
                // Once a frame is bad the digest is meaningless, but the
                // pipeline still has to drain so the workers can finish.
                if bad == 0 {
                    hasher.push_frame(&payload);
                }
            }
            Got::Err { seq, msg } => {
                // `u64::MAX` is the reader/worker sentinel, not a frame number:
                // reporting it printed "first bad frame 18446744073709551615".
                if seq == u64::MAX {
                    bad += 1;
                    eprintln!("{msg}");
                    continue;
                }
                frames += 1;
                bad += 1;
                if first_bad.is_none() {
                    first_bad = Some(seq);
                }
                // The worker's message already names the frame; prefixing it
                // again produced "frame 35: frame 35: ...".
                eprintln!("{msg}");
            }
        }
    }
    // A worker that panics drops its channel without reporting a bad frame;
    // the stream then ends early. Trusting `bad == 0` alone would print CLEAN
    // for a truncated archive, so the frame count must match the superblock.
    if bad == 0 && frames != plan.sb.frame_count {
        eprintln!(
            "archive declares {} frames, the reader produced {frames}",
            plan.sb.frame_count
        );
        bad += 1;
    }
    Ok(AuditReport {
        sb: plan.sb,
        frames,
        bad,
        first_bad,
        want: plan.hash,
        got: if bad == 0 {
            Some(hasher.finish())
        } else {
            None
        },
    })
}

pub fn unpack(path: &str, out: &str, threads: usize, dff: bool) -> Result<u64, String> {
    if same_file(path, out) {
        return Err(format!("{out}: input and output are the same file"));
    }
    let (plan, mut stream) = pipeline(path, threads, false)?;
    let tmp = temp_output(out);
    let ch = plan.sb.channels as usize;
    let tag: TagSource = plan.tag.clone();

    macro_rules! run {
        ($writer:expr) => {{
            // Drop the writer (and its handle on `tmp`) before unlinking a
            // failed temp; on Windows remove_file fails while it is open.
            let result = (|| -> Result<u64, String> {
                let mut writer = match $writer {
                    Ok(w) => w,
                    Err(e) => return Err(format!("{out}: {e}")),
                };
                let mut n = 0u64;
                let mut first_err: Option<String> = None;
                while let Some(got) = stream.next() {
                    match got {
                        Got::Ok { payload, .. } => {
                            n += 1;
                            if first_err.is_none() {
                                if let Err(e) = writer.push_frame(&payload) {
                                    first_err = Some(e.to_string());
                                }
                            }
                        }
                        Got::Err { msg, .. } => {
                            // Worker and reader messages already name the
                            // frame; prefixing again gave "frame 0: frame 0:".
                            if first_err.is_none() {
                                first_err = Some(msg);
                            }
                        }
                    }
                }
                if let Some(e) = first_err {
                    return Err(e);
                }
                writer.finish().map_err(|e| format!("{out}: {e}"))?;
                Ok(n)
            })();
            match result {
                Ok(n) => n,
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
            }
        }};
    }

    let frames = if dff {
        run!(ldsa_core::dff::DffWriter::create_with_tag(
            &tmp,
            plan.sb.sample_rate_hz,
            ch,
            plan.sb.bit_order,
            plan.sb.total_bits_per_channel,
            tag,
        ))
    } else {
        run!(ldsa_core::dsf::DsfWriter::create_with_tag(
            &tmp,
            plan.sb.sample_rate_hz,
            ch,
            plan.sb.bit_order,
            plan.sb.total_bits_per_channel,
            plan.sb.channel_layout,
            tag,
        ))
    };
    commit(&tmp, out)?;
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("ldsa-fast-dec-{}-{tag}", std::process::id()))
    }

    /// A DSF plus an archive of it that carries a real `HASH` chunk.
    fn fixture(tag: &str) -> (PathBuf, PathBuf) {
        let src = temp(&format!("{tag}.dsf"));
        let out = temp(&format!("{tag}.ldsa"));
        let mut w = ldsa_core::dsf::DsfWriter::create(
            src.to_str().unwrap(),
            2_822_400,
            2,
            0,
            4 * 4096 * 8,
            2,
            &[],
        )
        .expect("create dsf");
        for i in 0..4u8 {
            let a: Vec<u8> = (0..4096).map(|k| (k as u8).wrapping_add(i)).collect();
            let b: Vec<u8> = (0..4096).map(|k| (k as u8).wrapping_mul(7)).collect();
            w.push_frame(&[a, b]).expect("push");
        }
        w.finish().expect("finish dsf");
        let cfg = ldsa_core::format::EncodeConfig::default();
        ldsa_core::format::archive_streaming_fir_config(
            src.to_str().unwrap(),
            out.to_str().unwrap(),
            1,
            true,
            4096,
            true,
            &cfg,
        )
        .expect("archive");
        (src, out)
    }

    #[test]
    fn parallel_audit_matches_the_written_hash() {
        let (_src, out) = fixture("audit");
        let want = plan_file(out.to_str().unwrap())
            .expect("plan")
            .hash
            .expect("HASH");
        for threads in [1usize, 4] {
            let rep = audit(out.to_str().unwrap(), threads).expect("audit");
            assert_eq!(rep.bad, 0, "threads {threads} reported bad frames");
            assert_eq!(
                rep.got.expect("digest"),
                want,
                "digest at {threads} threads"
            );
        }
        let _ = std::fs::remove_file(out);
    }

    #[test]
    fn parallel_unpack_is_byte_identical() {
        let (src, out) = fixture("unpack");
        let back = temp("unpack-back.dsf");
        let _ = std::fs::remove_file(&back);
        let frames =
            unpack(out.to_str().unwrap(), back.to_str().unwrap(), 4, false).expect("unpack");
        assert!(frames > 0);
        assert_eq!(
            std::fs::read(&back).unwrap(),
            std::fs::read(&src).unwrap(),
            "parallel unpack is not byte-identical"
        );
        let _ = std::fs::remove_file(out);
        let _ = std::fs::remove_file(&src);
        let _ = std::fs::remove_file(back);
    }

    #[test]
    fn frame_spans_tile_the_region() {
        let (src, out) = fixture("spans");
        let p = plan_file(out.to_str().unwrap()).expect("plan");
        let mut at = p.layout.data_start();
        for k in 0..p.layout.frame_count() {
            let (s, e) = frame_span(&p.layout, k).expect("span");
            assert_eq!(s, at, "frame {k} does not start where the previous ended");
            assert!(e > s, "frame {k} has an empty span");
            at = e;
        }
        assert_eq!(
            at,
            p.layout.frame_end(),
            "spans do not cover the frame area"
        );
        let _ = std::fs::remove_file(out);
        let _ = std::fs::remove_file(&src);
    }
}
