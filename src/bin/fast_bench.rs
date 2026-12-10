use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| {
        eprintln!("usage: ldsa-fast-bench FILE.dsf [frame_bytes] [threads]");
        std::process::exit(2);
    });
    let frame_bytes: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(65536);
    let threads: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(1);

    let dsf = ldsa_core::dsf::read_dsf(&path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    });
    let container = ldsa_core::dsf::from_dsf(&dsf, frame_bytes);
    let payloads: Vec<Vec<u8>> = container
        .frames
        .iter()
        .flat_map(|f| f.payload.iter().cloned())
        .collect();
    let total: usize = payloads.iter().map(Vec::len).sum();

    // Scalar core, one thread.
    let t = Instant::now();
    let mut scalar_bytes = 0usize;
    for p in &payloads {
        let m = ldsa_core::fir::fit(p);
        scalar_bytes += ldsa_core::fir::pack(p, &m).len();
    }
    let scalar_s = t.elapsed().as_secs_f64();

    // Fast kernel, one thread.
    let t = Instant::now();
    let mut fast_bytes = 0usize;
    for p in &payloads {
        let m = ldsa_fast::fir::fit(p);
        fast_bytes += ldsa_fast::fir::pack_fused(p, &m).len();
    }
    let fast_s = t.elapsed().as_secs_f64();

    // Fast kernel, N threads: one whole frame per worker, no shared mutable state.
    let t = Instant::now();
    let n = threads.max(1).min(payloads.len().max(1));
    let chunk = payloads.len().div_ceil(n);
    let mut handles = Vec::new();
    for chunk in payloads.chunks(chunk) {
        let part = chunk.to_vec();
        handles.push(std::thread::spawn(move || {
            let mut blobs = Vec::with_capacity(part.len());
            for p in &part {
                let m = ldsa_fast::fir::fit(p);
                let blob = ldsa_fast::fir::pack_fused(p, &m);
                blobs.push((blob, p.clone(), m));
            }
            blobs
        }));
    }
    // Join first, stop the clock, and only then decode. Verification used to
    // run inside each worker, so it sat inside the timed window even though the
    // 1-thread loop decoded outside it — which flattered the scaling number.
    let fast_blobs: Vec<_> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    let fast_thread_s = t.elapsed().as_secs_f64();
    let mut fast_thread_bytes = 0usize;
    for (blob, p, m) in &fast_blobs {
        fast_thread_bytes += blob.len();
        let back = ldsa_fast::fir::unpack(blob, p.len(), m).expect("fast decode");
        assert_eq!(&back, p, "fast round trip");
    }

    let mb = total as f64 / 1e6;
    assert!(
        fast_s < scalar_s,
        "fast kernel is not faster than the scalar core ({fast_s:.3}s vs {scalar_s:.3}s); \
         this is a dispatch regression"
    );

    // Full-container fast encode, 1t and 6t.  This includes frame headers, the
    // superblock and the index; it is the number a product can quote.
    let t = Instant::now();
    let c1 = ldsa_fast::container::encode_fir(&container, 1);
    let c1_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let c6 = ldsa_fast::container::encode_fir(&container, 6);
    let c6_s = t.elapsed().as_secs_f64();
    assert_eq!(c1, c6, "fast container mismatch across thread counts");
    let back =
        ldsa_core::format::decode(&c6).unwrap_or_else(|e| panic!("fast container decode: {e}"));
    assert_eq!(back.frames.len(), container.frames.len());
    for (a, b) in back.frames.iter().zip(&container.frames) {
        assert_eq!(a.payload, b.payload, "fast container round trip");
    }
    println!(
        "container 1t {:7.3} s  {:7.2} MB/s  {:9} B",
        c1_s,
        mb / c1_s,
        c1.len()
    );
    println!(
        "container 6t {:7.3} s  {:7.2} MB/s  {:9} B",
        c6_s,
        mb / c6_s,
        c6.len()
    );
    println!(
        "{}: {:.2} MB, {} frames, frame {} B",
        path,
        mb,
        payloads.len(),
        frame_bytes
    );
    println!(
        "scalar 1t  {:7.3} s  {:7.2} MB/s  {:9} B",
        scalar_s,
        mb / scalar_s,
        scalar_bytes
    );
    println!(
        "ldsa-fast 1t  {:7.3} s  {:7.2} MB/s  {:9} B",
        fast_s,
        mb / fast_s,
        fast_bytes
    );
    println!(
        "ldsa-fast {}t  {:7.3} s  {:7.2} MB/s  {:9} B",
        n,
        fast_thread_s,
        mb / fast_thread_s,
        fast_thread_bytes
    );
    println!(
        "ldsa-fast/scalar {:.3}x at 1t, {:.3}x at {}t; size delta {:+.4}%",
        scalar_s / fast_s,
        scalar_s / fast_thread_s,
        n,
        100.0 * (fast_bytes as f64 - scalar_bytes as f64) / scalar_bytes as f64
    );
}
