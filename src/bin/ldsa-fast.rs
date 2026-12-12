use std::path::{Path, PathBuf};
use std::time::Instant;

const USAGE: &str = "\
usage:
  ldsa-fast FILE.dsf|FILE.dff OUT.ldsa [--threads N] [--stride N] [--verify]
  ldsa-fast DIR OUTDIR [--threads N] [--stride N] [--verify]   (encode only)
  ldsa-fast audit  FILE.ldsa [--threads N]
  ldsa-fast unpack FILE.ldsa OUT.dsf|OUT.dff [--dff] [--threads N]";

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match argv.first().map(String::as_str) {
        Some("audit") => audit_cmd(&argv[1..]),
        Some("unpack") => unpack_cmd(&argv[1..]),
        _ => encode_cmd(&argv),
    }
}

fn encode_cmd(argv: &[String]) {
    let mut args = argv.iter().cloned();
    let mut input = None;
    let mut output = None;
    let mut threads = default_threads();
    let mut verify = false;
    let mut stride = 0usize;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--threads" | "-j" => {
                threads = args
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| die("--threads needs a number"));
            }
            "--stride" => {
                stride = args
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| die("--stride needs a number"));
                if !(1..=1024).contains(&stride) {
                    die("--stride must be 1..=1024");
                }
            }
            "--verify" => verify = true,
            "--version" | "-V" => {
                println!("ldsa-fast {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            _ if a.starts_with('-') => die("unknown option"),
            _ if input.is_none() => input = Some(a),
            _ if output.is_none() => output = Some(a),
            _ => die("unexpected argument"),
        }
    }
    let input = input.unwrap_or_else(|| die(USAGE));
    let output = output.unwrap_or_else(|| die(USAGE));
    let threads = checked_threads(threads);

    if Path::new(&input).is_dir() {
        batch_encode(&input, &output, threads, stride, verify);
        return;
    }

    let t = Instant::now();
    let src = std::fs::metadata(&input).map(|m| m.len()).unwrap_or(0);
    // With `--verify`, verify the temp file before it replaces `output`: the old
    // order renamed first, so a failed check left a knowingly corrupt archive at
    // the destination and destroyed whatever was there before.
    let stats = encode_one(&input, &output, threads, stride, verify)
        .unwrap_or_else(|e| die(&format!("{output}: {e}")));
    println!(
        "{output}: {} frames, {} bytes, {:.2} MB/s ({}t, streaming)",
        stats.frames,
        stats.bytes,
        src as f64 / 1e6 / stats.seconds.max(1e-9),
        threads
    );
    if verify {
        println!("verify: ok ({:.2} s wall)", t.elapsed().as_secs_f64());
    }
}

fn encode_one(
    input: &str,
    output: &str,
    threads: usize,
    stride: usize,
    verify: bool,
) -> Result<ldsa_fast::container::StreamStats, String> {
    if verify {
        let s = if stride == 0 { 16 } else { stride };
        ldsa_fast::container::encode_fir_streaming_verified(input, output, threads, 65536, s)
    } else if stride == 0 {
        ldsa_fast::container::encode_fir_streaming(input, output, threads, 65536)
    } else {
        ldsa_fast::container::encode_fir_streaming_with_stride(
            input, output, threads, 65536, stride,
        )
    }
}

fn collect_sources(dir: &Path, out_canon: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            if p.canonicalize()
                .map(|c| c.starts_with(out_canon))
                .unwrap_or(false)
            {
                continue;
            }
            collect_sources(&p, out_canon, out);
        } else if ft.is_file() {
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
            if ext.eq_ignore_ascii_case("dsf") || ext.eq_ignore_ascii_case("dff") {
                out.push(p);
            }
        }
    }
}

/// Encode every `.dsf`/`.dff` under `input` into a mirrored tree under
/// `output`, one file at a time.
fn batch_encode(input: &str, output: &str, threads: usize, stride: usize, verify: bool) {
    let in_dir = Path::new(input);
    let out_dir = Path::new(output);
    if out_dir.exists() && !out_dir.is_dir() {
        die("when the input is a directory, the output must be a directory");
    }
    std::fs::create_dir_all(out_dir)
        .unwrap_or_else(|e| die(&format!("{}: {e}", out_dir.display())));
    let out_canon = out_dir
        .canonicalize()
        .unwrap_or_else(|_| out_dir.to_path_buf());
    if in_dir
        .canonicalize()
        .map(|c| c == out_canon)
        .unwrap_or(false)
    {
        die("the output directory must differ from the input directory");
    }
    let mut files = Vec::new();
    collect_sources(in_dir, &out_canon, &mut files);
    files.sort();
    if files.is_empty() {
        die("no .dsf or .dff files under the input directory");
    }

    let n = files.len();
    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut src_bytes = 0u64;
    let mut out_bytes = 0u64;
    let mut frames = 0u64;
    let mut secs = 0.0f64;
    let t0 = Instant::now();
    for (i, src) in files.iter().enumerate() {
        let rel = src.strip_prefix(in_dir).unwrap_or(src);
        let dest = out_dir.join(rel).with_extension("ldsa");
        if let Some(parent) = dest.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                eprintln!("[{}/{n}] {}: {e}", i + 1, dest.display());
                failed += 1;
                continue;
            }
        }
        let src_len = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
        let src_s = src.to_string_lossy();
        let dest_s = dest.to_string_lossy();
        print!("[{}/{}] {} -> {} ", i + 1, n, rel.display(), dest.display());
        match encode_one(&src_s, &dest_s, threads, stride, verify) {
            Ok(st) => {
                ok += 1;
                src_bytes += src_len;
                out_bytes += st.bytes;
                frames += st.frames;
                secs += st.seconds;
                println!(
                    "{} frames, {} bytes, {:.2} MB/s",
                    st.frames,
                    st.bytes,
                    src_len as f64 / 1e6 / st.seconds.max(1e-9)
                );
            }
            Err(e) => {
                failed += 1;
                println!("FAILED: {e}");
            }
        }
    }
    let ratio = if out_bytes > 0 {
        src_bytes as f64 / out_bytes as f64
    } else {
        0.0
    };
    println!(
        "\n{ok}/{n} files, {failed} failed, {frames} frames, {:.2} GB -> {:.2} GB, ratio {ratio:.4}, {:.1} MB/s, {:.1} s",
        src_bytes as f64 / 1e9,
        out_bytes as f64 / 1e9,
        src_bytes as f64 / 1e6 / secs.max(1e-9),
        t0.elapsed().as_secs_f64()
    );
    if failed > 0 {
        std::process::exit(1);
    }
}

fn audit_cmd(argv: &[String]) {
    let mut args = argv.iter().cloned();
    let mut path = None;
    let mut threads = default_threads();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--threads" | "-j" => {
                threads = args
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| die("--threads needs a number"));
            }
            "--version" | "-V" => {
                println!("ldsa-fast {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            _ if a.starts_with('-') => die("unknown option"),
            _ if path.is_none() => path = Some(a),
            _ => die("unexpected argument"),
        }
    }
    let path = path.unwrap_or_else(|| die(USAGE));
    let threads = checked_threads(threads);
    let rep =
        ldsa_fast::decode::audit(&path, threads).unwrap_or_else(|e| die(&format!("{path}: {e}")));
    let sb = &rep.sb;
    println!("ldsa-fast audit {path}");
    println!(
        "  {} ch, {} Hz, {} frames, {} B/ch",
        sb.channels, sb.sample_rate_hz, rep.frames, sb.payload_bytes
    );
    let bad = rep.bad as usize;
    println!(
        "  frames     {} ok, {} bad",
        (rep.frames as usize).saturating_sub(bad),
        bad
    );
    let mut hash_ok = true;
    if bad == 0 {
        if let Some(want) = rep.want {
            let got = rep.got.unwrap_or([0u8; 32]);
            hash_ok = got == want;
            println!("  hash       {}", if hash_ok { "ok" } else { "MISMATCH" });
        } else {
            println!("  hash       none");
        }
    } else {
        println!("  hash       not checked (bad frames)");
    }
    if let Some(seq) = rep.first_bad {
        println!("  first bad  frame {seq}");
    }
    if bad == 0 && hash_ok {
        println!("  verdict    CLEAN");
    } else {
        println!("  verdict    FAILED");
        std::process::exit(1);
    }
}

fn unpack_cmd(argv: &[String]) {
    let mut args = argv.iter().cloned();
    let mut positional = Vec::new();
    let mut threads = default_threads();
    let mut dff = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--threads" | "-j" => {
                threads = args
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| die("--threads needs a number"));
            }
            "--dff" => dff = true,
            "--version" | "-V" => {
                println!("ldsa-fast {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            _ if a.starts_with('-') => die("unknown option"),
            _ => positional.push(a),
        }
    }
    let (Some(input), Some(output)) = (positional.first(), positional.get(1)) else {
        die(USAGE)
    };
    if positional.len() > 2 {
        die("unexpected argument");
    }
    let threads = checked_threads(threads);
    let frames = ldsa_fast::decode::unpack(input, output, threads, dff)
        .unwrap_or_else(|e| die(&format!("{output}: {e}")));
    if dff {
        println!("{output}: {frames} frames (DSDIFF)");
    } else {
        println!("{output}: {frames} frames");
    }
}

fn checked_threads(threads: usize) -> usize {
    if !(1..=64).contains(&threads) {
        die("--threads must be 1..=64");
    }
    threads
}

fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8)
}

fn die(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(2);
}
