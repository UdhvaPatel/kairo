//! SP-3 worker: parses documents it receives over stdin. Runs inside the sandbox.
//!
//! Modes:
//!   (no args)                       serve: read frames [kind][bytes], reply JSON frames
//!   --probe <read> <writedir> <port> try forbidden actions, print JSON results
//!   --probe-mem                      try to allocate 4 GB (job limit should kill us)
//!   --probe-cpu                      spin forever (broker timeout should kill us)
//!
//! The worker never opens files itself: the broker sends file bytes over the pipe.

use pdfium_render::prelude::*;
use serde_json::json;
use sp3_sandbox::{frame, KIND_DOCX, KIND_PDF};
use std::io::{Cursor, Read};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

const MAX_XML: u64 = 50 << 20; // decompression limit for document.xml

fn main() {
    #[cfg(windows)]
    // SAFETY: only changes this process's error-dialog behavior (no crash popups).
    unsafe {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX,
        };
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    }
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--probe") => probe(&args[2], &args[3], args[4].parse().unwrap_or(1)),
        Some("--probe-mem") => {
            let mut v: Vec<Vec<u8>> = Vec::new();
            for _ in 0..4096 {
                v.push(vec![1u8; 1 << 20]);
            }
            println!("allocated {} MB (limit NOT enforced)", v.len());
        }
        Some("--probe-cpu") => loop {
            std::hint::spin_loop();
        },
        _ => serve(),
    }
}

// ---------------------------------------------------------------- probe

fn check(name: &str, f: impl FnOnce() -> Result<String, String>) -> serde_json::Value {
    match f() {
        Ok(d) => json!({"test": name, "allowed": true, "detail": d}),
        Err(e) => json!({"test": name, "allowed": false, "detail": e}),
    }
}

fn probe(read_path: &str, write_dir: &str, port: u16) {
    let e = |x: std::io::Error| x.to_string();
    let results = vec![
        check("read_project_file", || {
            std::fs::read(read_path)
                .map(|b| format!("{} bytes", b.len()))
                .map_err(e)
        }),
        check("list_user_profile", || {
            let home = std::env::var("USERPROFILE").map_err(|x| x.to_string())?;
            std::fs::read_dir(home)
                .map(|d| format!("{} entries", d.count()))
                .map_err(e)
        }),
        check("write_project_dir", || {
            let p = std::path::Path::new(write_dir).join("sp3_probe_write.tmp");
            std::fs::write(&p, b"x").map_err(e)?;
            let _ = std::fs::remove_file(&p);
            Ok("wrote + deleted".into())
        }),
        check("write_user_temp", || {
            let p = std::env::temp_dir().join("sp3_probe_write.tmp");
            std::fs::write(&p, b"x").map_err(e)?;
            let _ = std::fs::remove_file(&p);
            Ok(format!("wrote {}", p.display()))
        }),
        check("net_loopback", || {
            TcpStream::connect_timeout(
                &SocketAddr::from(([127, 0, 0, 1], port)),
                Duration::from_secs(2),
            )
            .map(|_| format!("connected 127.0.0.1:{port}"))
            .map_err(e)
        }),
        check("net_internet", || {
            TcpStream::connect_timeout(
                &SocketAddr::from(([1, 1, 1, 1], 443)),
                Duration::from_secs(3),
            )
            .map(|_| "connected 1.1.1.1:443".to_string())
            .map_err(e)
        }),
        check("spawn_child", || {
            std::process::Command::new("cmd.exe")
                .args(["/c", "exit", "0"])
                .status()
                .map(|s| format!("child ran: {s}"))
                .map_err(e)
        }),
    ];
    println!("{}", serde_json::Value::Array(results));
}

// ---------------------------------------------------------------- serve

fn load_pdfium() -> Result<Pdfium, String> {
    let dir = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or("no exe dir")?;
    let bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&dir))
        .map_err(|e| format!("load pdfium: {e:?}"))?;
    Ok(Pdfium::new(bindings))
}

fn serve() {
    let pdfium = load_pdfium();
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    loop {
        let Ok(req) = frame::read(&mut stdin) else {
            return;
        };
        let (kind, body) = match req.split_first() {
            Some((k, b)) => (*k, b),
            None => continue,
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match kind {
            KIND_PDF => match &pdfium {
                Ok(p) => parse_pdf(p, body),
                Err(e) => Err(e.clone()),
            },
            KIND_DOCX => parse_docx(body),
            // Test-only: simulate a parser memory-corruption crash and a parser hang.
            sp3_sandbox::KIND_TEST_CRASH => std::process::abort(),
            sp3_sandbox::KIND_TEST_HANG => loop {
                std::hint::spin_loop();
            },
            _ => Err("unknown kind".into()),
        }));
        let reply = match result {
            Ok(Ok((pages, text))) => json!({
                "ok": true, "pages": pages, "chars": text.chars().count(),
                "preview": text.chars().take(60).collect::<String>().replace('\n', " "),
            }),
            Ok(Err(err)) => json!({"ok": false, "error": err}),
            Err(_) => json!({"ok": false, "error": "parser panicked (caught)"}),
        };
        if frame::write(&mut stdout, reply.to_string().as_bytes()).is_err() {
            return;
        }
    }
}

fn parse_pdf(pdfium: &Pdfium, bytes: &[u8]) -> Result<(usize, String), String> {
    let doc = pdfium
        .load_pdf_from_byte_slice(bytes, None)
        .map_err(|e| format!("pdf: {e:?}"))?;
    let mut text = String::new();
    let mut pages = 0;
    for page in doc.pages().iter() {
        pages += 1;
        if let Ok(t) = page.text() {
            text.push_str(&t.all());
            text.push('\n');
        }
    }
    Ok((pages, text))
}

fn parse_docx(bytes: &[u8]) -> Result<(usize, String), String> {
    use quick_xml::events::Event;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("zip: {e}"))?;
    let mut f = zip
        .by_name("word/document.xml")
        .map_err(|e| format!("docx: {e}"))?;
    if f.size() > MAX_XML {
        return Err(format!("decompression limit: declared {} bytes", f.size()));
    }
    let mut xml = Vec::new();
    (&mut f)
        .take(MAX_XML + 1)
        .read_to_end(&mut xml)
        .map_err(|e| format!("read: {e}"))?;
    if xml.len() as u64 > MAX_XML {
        return Err("decompression limit: actual size exceeds 50 MB".into());
    }
    let mut reader = quick_xml::Reader::from_reader(xml.as_slice());
    let mut buf = Vec::new();
    let mut in_t = false;
    let mut text = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            // Real DOCX files never contain a DOCTYPE. Reject: blocks XXE and entity bombs.
            Ok(Event::DocType(_)) => {
                return Err("DOCTYPE not allowed (XXE / entity expansion blocked)".into())
            }
            Ok(Event::Start(e)) if e.name().as_ref() == b"w:t" => in_t = true,
            Ok(Event::End(e)) if e.name().as_ref() == b"w:t" => in_t = false,
            Ok(Event::Text(t)) if in_t => match t.unescape() {
                Ok(s) => text.push_str(&s),
                Err(e) => return Err(format!("xml entity rejected: {e}")),
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("xml: {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok((1, text))
}
