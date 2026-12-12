use std::path::PathBuf;

fn vectors() -> PathBuf {
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    if local.join("base.dsf").exists() {
        local
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/vectors")
    }
}

/// The encoder writes `OUT.<pid>.<nanos>.tmp`, so look for any sibling with
/// that stem instead of the pre-0.11 fixed `OUT.tmp` name.
fn tmp_left(out: &std::path::Path) -> bool {
    let Some(name) = out.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let dir = out.parent().unwrap_or(std::path::Path::new("."));
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten().any(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                n.starts_with(name) && n.ends_with(".tmp")
            })
        })
        .unwrap_or(false)
}

fn base() -> ldsa_core::format::Container {
    let p = vectors().join("base.dsf");
    let d = ldsa_core::dsf::read_dsf(p.to_str().unwrap()).expect("base.dsf");
    ldsa_core::dsf::from_dsf(&d, 4096)
}

#[test]
fn streaming_container_round_trips() {
    let p = vectors().join("base.dsf");
    let out = std::env::temp_dir().join(format!("ldsa-fast-stream-{}.ldsa", std::process::id()));
    let stats = ldsa_fast::container::encode_fir_streaming(
        p.to_str().unwrap(),
        out.to_str().unwrap(),
        6,
        4096,
    )
    .expect("stream");
    assert_eq!(stats.frames, 4);
    let bytes = std::fs::read(&out).unwrap();
    let back = ldsa_core::format::decode(&bytes).expect("decode stream");
    let d = ldsa_core::dsf::read_dsf(p.to_str().unwrap()).unwrap();
    let expect = ldsa_core::dsf::from_dsf(&d, 4096);
    assert_eq!(back.frames.len(), expect.frames.len());
    for (a, b) in back.frames.iter().zip(&expect.frames) {
        assert_eq!(a.payload, b.payload);
    }
    let _ = std::fs::remove_file(out);
}

#[test]
fn dff_input_encodes_verifies_and_audits_like_the_dsf() {
    let dir = vectors();
    let dff = dir.join("base.dff");
    if !dff.exists() {
        return;
    }
    let pid = std::process::id();
    let out_dff = std::env::temp_dir().join(format!("ldsa-fast-dff-{pid}.ldsa"));
    let out_dsf = std::env::temp_dir().join(format!("ldsa-fast-dsf-{pid}.ldsa"));
    let s = ldsa_fast::container::encode_fir_streaming_verified(
        dff.to_str().unwrap(),
        out_dff.to_str().unwrap(),
        4,
        4096,
        16,
    )
    .expect("dff verify");
    assert_eq!(s.frames, 4);
    ldsa_fast::container::encode_fir_streaming(
        dir.join("base.dsf").to_str().unwrap(),
        out_dsf.to_str().unwrap(),
        4,
        4096,
    )
    .expect("dsf");

    let a = ldsa_core::format::decode(&std::fs::read(&out_dff).unwrap()).expect("decode dff");
    let b = ldsa_core::format::decode(&std::fs::read(&out_dsf).unwrap()).expect("decode dsf");
    assert_eq!(a.sb.bit_order, 1);
    assert_eq!(a.sb.channel_layout, 0);
    assert_eq!(
        ldsa_core::canonical::digest_of(&a),
        ldsa_core::canonical::digest_of(&b)
    );
    let _ = std::fs::remove_file(out_dff);
    let _ = std::fs::remove_file(out_dsf);
}

#[test]
fn streaming_progress_and_cancel_are_bounded() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let p = vectors().join("base.dsf");
    let out = std::env::temp_dir().join(format!("ldsa-fast-cancel-{}.ldsa", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let cancel = AtomicBool::new(true);
    let e = ldsa_fast::container::encode_fir_streaming_controlled(
        p.to_str().unwrap(),
        out.to_str().unwrap(),
        2,
        4096,
        16,
        None,
        Some(&cancel),
        false,
    );
    assert!(e.is_err() && e.unwrap_err().contains("cancelled"));
    assert!(!out.exists());
    assert!(!tmp_left(&out), "temp file left behind");

    let mut n = 0;
    let stats = ldsa_fast::container::encode_fir_streaming_controlled(
        p.to_str().unwrap(),
        out.to_str().unwrap(),
        2,
        4096,
        16,
        Some(&mut |_| n += 1),
        None,
        false,
    )
    .expect("progress stream");
    assert!(n > 0);
    assert!(stats.bytes > 0);
    assert!(out.exists());
    assert!(!tmp_left(&out), "temp file left behind");
    let _ = std::fs::remove_file(&out);

    // Cancel from the progress callback: the next frame must stop, and the
    // partial temp file must be removed.
    let out2 =
        std::env::temp_dir().join(format!("ldsa-fast-live-cancel-{}.ldsa", std::process::id()));
    let _ = std::fs::remove_file(&out2);
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let c2 = std::sync::Arc::clone(&cancel);
    let seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen2 = std::sync::Arc::clone(&seen);
    let e = ldsa_fast::container::encode_fir_streaming_controlled(
        p.to_str().unwrap(),
        out2.to_str().unwrap(),
        2,
        4096,
        16,
        Some(&mut move |_| {
            seen2.fetch_add(1, Ordering::SeqCst);
            c2.store(true, Ordering::SeqCst);
        }),
        Some(&cancel),
        false,
    );
    assert!(e.is_err() && e.unwrap_err().contains("cancelled"));
    assert!(seen.load(Ordering::SeqCst) > 0);
    assert!(!out2.exists());
    assert!(!tmp_left(&out2), "temp file left behind");
}

#[test]
fn parallel_verify_matches_single_threaded() {
    let p = vectors().join("base.dsf");
    let out = std::env::temp_dir().join(format!("ldsa-fast-verify-{}.ldsa", std::process::id()));
    let _ = std::fs::remove_file(&out);
    ldsa_fast::container::encode_fir_streaming_verified(
        p.to_str().unwrap(),
        out.to_str().unwrap(),
        4,
        4096,
        16,
    )
    .expect("verified encode");
    ldsa_fast::container::verify_stream(p.to_str().unwrap(), out.to_str().unwrap())
        .expect("single-thread verify");
    for threads in [1usize, 2, 4, 6] {
        ldsa_fast::container::verify_stream_parallel(
            p.to_str().unwrap(),
            out.to_str().unwrap(),
            threads,
        )
        .unwrap_or_else(|e| panic!("{threads} threads: {e}"));
    }
    let _ = std::fs::remove_file(out);
}

#[test]
fn parallel_verify_rejects_a_corrupted_frame() {
    let p = vectors().join("base.dsf");
    let out = std::env::temp_dir().join(format!("ldsa-fast-bad-{}.ldsa", std::process::id()));
    let _ = std::fs::remove_file(&out);
    ldsa_fast::container::encode_fir_streaming(p.to_str().unwrap(), out.to_str().unwrap(), 2, 4096)
        .expect("encode");
    let mut bytes = std::fs::read(&out).expect("read");
    let mid = bytes.len() / 2;
    bytes[mid] ^= 1;
    std::fs::write(&out, &bytes).expect("write corrupt");
    for threads in [1usize, 4] {
        let e = ldsa_fast::container::verify_stream_parallel(
            p.to_str().unwrap(),
            out.to_str().unwrap(),
            threads,
        )
        .expect_err("corrupt archive must fail verification");
        assert!(!e.is_empty(), "{threads} threads: empty error");
    }
    let _ = std::fs::remove_file(out);
}

#[test]
fn stride_matches_the_core_at_the_same_setting() {
    let l = base();
    for stride in [1usize, 4, 16] {
        let a = ldsa_fast::container::encode_fir_with_stride(&l, 2, stride);
        let cfg = ldsa_core::format::EncodeConfig {
            probs_stride: stride,
            ..Default::default()
        };
        let c = ldsa_core::format::encode_fir_with_config(&l, false, false, &cfg);
        assert_eq!(
            a, c,
            "stride {stride}: fast output differs from the scalar container"
        );
    }
}

#[test]
fn fast_container_round_trips_and_threads_agree() {
    let l = base();
    let core = ldsa_core::format::encode_fir(&l, false, false);
    let one = ldsa_fast::container::encode_fir(&l, 1);
    let six = ldsa_fast::container::encode_fir(&l, 6);
    assert_eq!(one, six, "1-thread and 6-thread fast containers differ");
    assert_eq!(
        one, core,
        "fast container differs from the scalar container"
    );
    println!(
        "core {} B, fast {} B, core/fast {:.2}x",
        core.len(),
        one.len(),
        core.len() as f64 / one.len() as f64
    );

    for (name, bytes) in [("1t", &one), ("6t", &six)] {
        let back = ldsa_core::format::decode(bytes).expect("decode fast container");
        assert_eq!(back.frames.len(), l.frames.len(), "{name} frame count");
        for (a, b) in back.frames.iter().zip(&l.frames) {
            assert_eq!(a.index, b.index, "{name} frame index");
            assert_eq!(a.payload, b.payload, "{name} frame payload");
        }
    }
}

/// Incompressible material takes the verbatim branch on every channel, which is
/// the branch whose length prefix this encoder used to truncate. The scalar and
/// vector paths must still agree byte for byte — that parity claim is what makes
/// the fast encoder usable for archival work at all.
#[test]
fn fast_and_core_produce_identical_bytes_for_incompressible_frames() {
    use ldsa_core::format::{Container, Frame, Superblock};

    fn noise(n: usize, seed: u64) -> Vec<u8> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (s >> 24) as u8
            })
            .collect()
    }

    for pb in [4096u32, 65536] {
        let frames = 2u64;
        let c = Container {
            sb: Superblock {
                version_major: 0,
                version_minor: ldsa_core::format::VERSION_MINOR,
                flags: 0,
                sample_rate_hz: 2_822_400,
                channels: 2,
                channel_layout: 2,
                bit_order: 0,
                tier: 0,
                payload_bytes: pb,
                frame_count: frames,
                total_bits_per_channel: frames * pb as u64 * 8,
                index_offset: 0,
                context_k: 0,
            },
            frames: (0..frames)
                .map(|i| Frame {
                    index: i as u32,
                    entry_disparity: vec![0, 0],
                    payload: vec![
                        noise(pb as usize, 0x9E37_79B9_7F4A_7C15 + i),
                        noise(pb as usize, 0xD1B5_4A32_D192_ED03 + i),
                    ],
                })
                .collect(),
        };
        let core = ldsa_core::format::encode_fir(&c, false, false);
        let fast = ldsa_fast::container::encode_fir(&c, 6);
        assert_eq!(
            fast, core,
            "pb={pb}: accelerated bytes differ from the core"
        );
        assert!(
            ldsa_core::format::decode(&fast).is_ok(),
            "pb={pb}: accelerated output must decode"
        );
    }
}

#[test]
fn oversize_frame_bytes_is_refused_before_writing() {
    let src = vectors().join("base.dsf");
    let out = std::env::temp_dir().join(format!("ldsa-fast-big-{}.ldsa", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let err = ldsa_fast::container::encode_fir_streaming(
        src.to_str().unwrap(),
        out.to_str().unwrap(),
        1,
        69_632,
    )
    .unwrap_err();
    assert!(err.contains("65536"), "{err}");
    assert!(!out.exists(), "a refused encode must not leave a file");
}

#[test]
fn verify_rejects_metadata_that_disagrees_with_the_source() {
    let src = vectors().join("base.dsf");
    let out = std::env::temp_dir().join(format!("ldsa-fast-meta-{}.ldsa", std::process::id()));
    let _ = std::fs::remove_file(&out);
    ldsa_fast::container::encode_fir_streaming(
        src.to_str().unwrap(),
        out.to_str().unwrap(),
        2,
        65_536,
    )
    .expect("encode");
    let mut bytes = std::fs::read(&out).unwrap();
    bytes[12..16].copy_from_slice(&44_100u32.to_le_bytes()); // sample rate
    let crc = ldsa_core::format::superblock_crc(&bytes[..64]);
    bytes[48..52].copy_from_slice(&crc.to_le_bytes());
    std::fs::write(&out, &bytes).unwrap();
    let err = ldsa_fast::container::verify_stream(src.to_str().unwrap(), out.to_str().unwrap())
        .unwrap_err();
    assert!(err.contains("sample rate"), "{err}");
    let _ = std::fs::remove_file(out);
}

#[test]
fn verify_rejects_lost_or_changed_metadata() {
    let src = vectors().join("base.dsf");
    let out = std::env::temp_dir().join(format!("ldsa-fast-tag-{}.ldsa", std::process::id()));
    let _ = std::fs::remove_file(&out);
    ldsa_fast::container::encode_fir_streaming(
        src.to_str().unwrap(),
        out.to_str().unwrap(),
        1,
        65_536,
    )
    .expect("encode");
    ldsa_core::format::attach_metadata_file(out.to_str().unwrap(), b"ID3\x04extra").unwrap();
    let err = ldsa_fast::container::verify_stream(src.to_str().unwrap(), out.to_str().unwrap())
        .unwrap_err();
    assert!(err.contains("metadata"), "{err}");
    let _ = std::fs::remove_file(out);
}

/// A source that carries a tag must verify cleanly end to end: the encoder
/// copies the tag, and the verifier compares it byte for byte. Only the
/// rejection cases existed before.
#[test]
fn verify_accepts_a_tagged_source() {
    let tag = b"ID3\x04\x00\x00\x00\x00\x00\x00hermes-tag".to_vec();
    let src = std::env::temp_dir().join(format!("ldsa-fast-tagdsf-{}.dsf", std::process::id()));
    let out = std::env::temp_dir().join(format!("ldsa-fast-tagout-{}.ldsa", std::process::id()));
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out);
    let mut w = ldsa_core::dsf::DsfWriter::create_with_tag(
        src.to_str().unwrap(),
        2_822_400,
        2,
        0,
        4 * 4096 * 8,
        2,
        ldsa_core::format::TagSource::Slice(tag.clone()),
    )
    .expect("create tagged dsf");
    for i in 0..4u8 {
        let a: Vec<u8> = (0..4096).map(|k| (k as u8).wrapping_add(i)).collect();
        let b: Vec<u8> = (0..4096).map(|k| (k as u8).wrapping_mul(7)).collect();
        w.push_frame(&[a, b]).expect("push");
    }
    w.finish().expect("finish tagged dsf");

    ldsa_fast::container::encode_fir_streaming_verified(
        src.to_str().unwrap(),
        out.to_str().unwrap(),
        4,
        4096,
        16,
    )
    .expect("a tagged source must verify");
    let got =
        ldsa_core::format::read_chunk_file(out.to_str().unwrap(), *ldsa_core::format::META_FOURCC)
            .expect("read chunk")
            .expect("tag chunk present");
    assert_eq!(got, tag, "tag was not carried or was changed");
    let _ = std::fs::remove_file(src);
    let _ = std::fs::remove_file(out);
}
