//! SP-3 broker (plays the role of kairo-core).
//!
//!   sp3-broker probe                       containment matrix for all sandbox modes
//!   sp3-broker parse <dir> [mode] [--fresh] parse every file in <dir> via sandboxed workers
//!       mode = plain | lowil | appcontainer (default appcontainer)
//!       --fresh = new worker per file (default: reuse worker, restart after crash/timeout)

#[cfg(not(windows))]
fn main() {
    eprintln!("SP-3 is Windows-only.");
}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    imp::run()
}

#[cfg(windows)]
mod imp {
    use sp3_sandbox::sandbox::{spawn, AppContainer, Child, Limits, Mode};
    use sp3_sandbox::{frame, KIND_DOCX, KIND_PDF};
    use std::io::{self, Read};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    const AC_NAME: &str = "Kairo.Spike3.ParseWorker";
    const MEM_LIMIT: usize = 512 << 20;
    const FILE_TIMEOUT: Duration = Duration::from_secs(10);
    const MAX_FILE: u64 = 50 << 20;

    fn exe_dir() -> PathBuf {
        std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    fn worker_exe() -> PathBuf {
        exe_dir().join("sp3-worker.exe")
    }

    fn parse_mode(s: &str) -> Mode {
        match s {
            "plain" => Mode::Plain,
            "lowil" => Mode::LowIl,
            _ => Mode::AppContainer,
        }
    }

    fn appcontainer() -> io::Result<AppContainer> {
        let ac = AppContainer::open(AC_NAME)?;
        ac.grant_read_execute(&worker_exe())?;
        let dll = exe_dir().join("pdfium.dll");
        if dll.exists() {
            ac.grant_read_execute(&dll)?;
        }
        Ok(ac)
    }

    fn drain(mut f: std::fs::File) -> Receiver<String> {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = f.read_to_string(&mut s);
            let _ = tx.send(s);
        });
        rx
    }

    pub fn run() -> io::Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        match args.first().map(String::as_str) {
            Some("probe") => probe(),
            Some("parse") => {
                let dir = PathBuf::from(args.get(1).expect("parse <dir>"));
                let mode = parse_mode(args.get(2).map(String::as_str).unwrap_or("appcontainer"));
                let fresh = args.iter().any(|a| a == "--fresh");
                parse(&dir, mode, fresh)
            }
            _ => {
                eprintln!(
                    "usage: sp3-broker probe | parse <dir> [plain|lowil|appcontainer] [--fresh]"
                );
                Ok(())
            }
        }
    }

    // ------------------------------------------------------------ probe

    fn probe() -> io::Result<()> {
        let ac = appcontainer()?;
        println!("AppContainer SID: {}\n", ac.sid_string);
        let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let read_target = project.join("../../README.md").canonicalize()?;
        let limits = Limits {
            memory_bytes: MEM_LIMIT,
        };

        let mut table: Vec<(String, Vec<(String, bool, String)>)> = Vec::new();
        for mode in [Mode::Plain, Mode::LowIl, Mode::AppContainer] {
            // Test-only loopback listener (lets us see if the worker can reach localhost).
            let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
            let port = listener.local_addr()?.port().to_string();
            let read_s = read_target.to_string_lossy().replace(r"\\?\", "");
            let write_s = project.to_string_lossy().to_string();
            let mut child = match spawn(
                &worker_exe(),
                &["--probe", &read_s, &write_s, &port],
                mode,
                Some(&ac),
                &limits,
            ) {
                Ok(c) => c,
                Err(e) => {
                    println!("{}: failed to start worker: {e}", mode.name());
                    continue;
                }
            };
            drop(child.stdin.take());
            let out = drain(child.stdout.take().unwrap());
            let err = drain(child.stderr.take().unwrap());
            let code = child.wait(20_000);
            let stdout = out.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
            let stderr = err.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
            let parsed: Vec<serde_json::Value> =
                serde_json::from_str(stdout.trim()).unwrap_or_default();
            if parsed.is_empty() {
                println!(
                    "{}: no probe output (exit {code:?}) stderr: {}",
                    mode.name(),
                    stderr.trim()
                );
            }
            let rows = parsed
                .iter()
                .map(|v| {
                    (
                        v["test"].as_str().unwrap_or("").to_string(),
                        v["allowed"].as_bool().unwrap_or(false),
                        v["detail"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect();
            table.push((mode.name().to_string(), rows));
        }

        // Print matrix
        println!(
            "| Test | {} |",
            table
                .iter()
                .map(|(m, _)| m.as_str())
                .collect::<Vec<_>>()
                .join(" | ")
        );
        println!("|---|{}", "---|".repeat(table.len()));
        if let Some((_, first)) = table.first() {
            for (i, (test, _, _)) in first.iter().enumerate() {
                let cells: Vec<String> = table
                    .iter()
                    .map(|(_, rows)| match rows.get(i) {
                        Some((_, true, _)) => "ALLOWED".to_string(),
                        Some((_, false, _)) => "blocked".to_string(),
                        None => "?".to_string(),
                    })
                    .collect();
                println!("| {test} | {} |", cells.join(" | "));
            }
        }
        println!("\nDetails:");
        for (m, rows) in &table {
            for (t, a, d) in rows {
                println!(
                    "  [{m}] {t}: {} ({d})",
                    if *a { "ALLOWED" } else { "blocked" }
                );
            }
        }

        // Resource limits (sandboxed modes only)
        println!("\nResource limits:");
        for mode in [Mode::LowIl, Mode::AppContainer] {
            let c = spawn(&worker_exe(), &["--probe-mem"], mode, Some(&ac), &limits)?;
            let code = c.wait(30_000);
            println!(
                "  [{}] memory bomb (4 GB): exit {:?}, peak {} MB (limit {} MB)",
                mode.name(),
                code.map(|c| format!("0x{c:08X}")),
                c.peak_memory() >> 20,
                MEM_LIMIT >> 20
            );
            let c = spawn(&worker_exe(), &["--probe-cpu"], mode, Some(&ac), &limits)?;
            let t = Instant::now();
            let still_running = c.wait(2_000).is_none();
            c.kill();
            let code = c.wait(5_000);
            println!(
                "  [{}] infinite loop: running after 2 s = {still_running}, killed by broker in {} ms total, exit {:?}",
                mode.name(),
                t.elapsed().as_millis(),
                code.map(|c| format!("0x{c:08X}"))
            );
        }
        Ok(())
    }

    // ------------------------------------------------------------ parse

    struct Worker {
        child: Child,
        stdin: std::fs::File,
        rx: Receiver<io::Result<Vec<u8>>>,
    }

    fn start_worker(mode: Mode, ac: Option<&AppContainer>) -> io::Result<(Worker, Duration)> {
        let t = Instant::now();
        let mut child = spawn(
            &worker_exe(),
            &[],
            mode,
            ac,
            &Limits {
                memory_bytes: MEM_LIMIT,
            },
        )?;
        let stdin = child.stdin.take().unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let _ = drain(child.stderr.take().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || loop {
            let r = frame::read(&mut stdout);
            let end = r.is_err();
            if tx.send(r).is_err() || end {
                break;
            }
        });
        Ok((Worker { child, stdin, rx }, t.elapsed()))
    }

    fn kind_of(p: &Path) -> Option<u8> {
        match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "pdf" => Some(KIND_PDF),
            "docx" => Some(KIND_DOCX),
            "crash" => Some(sp3_sandbox::KIND_TEST_CRASH),
            "hang" => Some(sp3_sandbox::KIND_TEST_HANG),
            _ => None,
        }
    }

    fn parse(dir: &Path, mode: Mode, fresh: bool) -> io::Result<()> {
        let ac = if mode == Mode::AppContainer {
            Some(appcontainer()?)
        } else {
            None
        };
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        files.sort();

        println!(
            "Mode: {} | worker reuse: {} | timeout {:?} | memory {} MB\n",
            mode.name(),
            !fresh,
            FILE_TIMEOUT,
            MEM_LIMIT >> 20
        );
        println!("| File | Result | ms | Detail |\n|---|---|---|---|");

        let mut worker: Option<Worker> = None;
        let mut spawns = 0u32;
        let mut spawn_total = Duration::ZERO;
        let mut restarts = 0u32;
        let mut peak = 0usize;
        let mut ok_ms: Vec<f64> = Vec::new();
        let total = Instant::now();

        for path in &files {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let Some(kind) = kind_of(path) else { continue };
            let size = std::fs::metadata(path)?.len();
            if size > MAX_FILE {
                println!("| {name} | skipped | 0 | larger than 50 MB |");
                continue;
            }
            let bytes = std::fs::read(path)?;
            if fresh || worker.is_none() {
                let (w, d) = start_worker(mode, ac.as_ref())?;
                spawns += 1;
                spawn_total += d;
                worker = Some(w);
            }
            let w = worker.as_mut().unwrap();
            let mut msg = Vec::with_capacity(bytes.len() + 1);
            msg.push(kind);
            msg.extend_from_slice(&bytes);

            let t = Instant::now();
            let sent = frame::write(&mut w.stdin, &msg);
            let outcome = match sent {
                Err(e) => Err(format!("send failed: {e}")),
                Ok(()) => match w.rx.recv_timeout(FILE_TIMEOUT) {
                    Ok(Ok(reply)) => Ok(String::from_utf8_lossy(&reply).to_string()),
                    Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                        let code = w.child.wait(1_000);
                        Err(format!(
                            "worker died, exit {:?}",
                            code.map(|c| format!("0x{c:08X}"))
                        ))
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        w.child.kill();
                        Err(format!("timeout after {:?}, worker killed", FILE_TIMEOUT))
                    }
                },
            };
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            peak = peak.max(w.child.peak_memory());

            match outcome {
                Ok(json) => {
                    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
                    if v["ok"].as_bool() == Some(true) {
                        ok_ms.push(ms);
                        println!(
                            "| {name} | ok | {ms:.1} | {} pages, {} chars: \"{}\" |",
                            v["pages"],
                            v["chars"],
                            v["preview"].as_str().unwrap_or("")
                        );
                    } else {
                        println!(
                            "| {name} | rejected | {ms:.1} | {} |",
                            v["error"].as_str().unwrap_or("?")
                        );
                    }
                }
                Err(e) => {
                    println!("| {name} | **contained** | {ms:.1} | {e} |");
                    worker = None; // restart on next file
                    restarts += 1;
                }
            }
            if fresh {
                worker = None;
            }
        }
        ok_ms.sort_by(|a, b| a.total_cmp(b));
        let med = ok_ms.get(ok_ms.len() / 2).copied().unwrap_or(0.0);
        println!(
            "\nSummary: {} files in {:.2} s | worker spawns {spawns} (avg {:.1} ms) | restarts after crash/timeout {restarts} | median ok-parse {med:.1} ms | peak worker memory {} MB",
            files.len(),
            total.elapsed().as_secs_f64(),
            if spawns > 0 { spawn_total.as_secs_f64() * 1000.0 / spawns as f64 } else { 0.0 },
            peak >> 20
        );
        Ok(())
    }
}
