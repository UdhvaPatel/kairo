//! Integration tests: real worker binary inside the AppContainer sandbox (Windows only).
//!
//! PDF tests need `pdfium.dll`. They copy it next to the test worker from
//! `KAIRO_PDFIUM_DLL` or `spikes/sp3-sandbox/vendor/pdfium/bin/pdfium.dll` if present,
//! and are skipped (with a message) otherwise.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kairo_parse::broker::{Broker, BrokerConfig, ParseError};
use kairo_parse::formats::fixtures;
use kairo_parse::{Kind, ParsedDoc};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

// Tests share one AppContainer profile and worker exe; run them one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|p| p.into_inner())
}

fn worker() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_kairo-parse-worker"))
}

fn pdfium_available() -> bool {
    let target = worker().parent().unwrap().join("pdfium.dll");
    if target.exists() {
        return true;
    }
    let src = std::env::var_os("KAIRO_PDFIUM_DLL")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../spikes/sp3-sandbox/vendor/pdfium/bin/pdfium.dll")
        });
    src.exists() && std::fs::copy(&src, &target).is_ok()
}

fn broker() -> Broker {
    let mut cfg = BrokerConfig::new(worker());
    cfg.base_timeout = Duration::from_secs(5);
    Broker::new(cfg).expect("broker")
}

fn ok(r: Result<ParsedDoc, ParseError>) -> ParsedDoc {
    match r {
        Ok(d) => d,
        Err(e) => panic!("expected success, got {e}"),
    }
}

/// Minimal valid PDF with one text line per page.
fn make_pdf(pages: &[&str]) -> Vec<u8> {
    let n = pages.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + i * 2)).collect();
    let mut objs = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    for (i, t) in pages.iter().enumerate() {
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            5 + i * 2
        ));
        let s = format!("BT /F1 12 Tf 72 720 Td ({t}) Tj ET");
        objs.push(format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len()));
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let x = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offs {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[test]
fn office_and_text_formats_parse_in_sandbox() {
    let _g = lock();
    let mut b = broker();
    let d = ok(b.parse_bytes(
        Kind::Docx as u8,
        &fixtures::docx(&[("Termination", Some("Heading1")), ("60 days notice", None)]),
    ));
    assert_eq!(d.sections[0].heading.as_deref(), Some("Termination"));
    let d = ok(b.parse_bytes(
        Kind::Pptx as u8,
        &fixtures::pptx(&["Q3 review", "Revenue up 12%"]),
    ));
    assert_eq!(d.sections.len(), 2);
    let d = ok(b.parse_bytes(
        Kind::Xlsx as u8,
        &fixtures::xlsx(
            "Invoices",
            &[&["Vendor", "Amount"], &["Sharma Traders", "125000"]],
        ),
    ));
    assert!(d.full_text().contains("Sharma Traders"));
    let d = ok(b.parse_bytes(Kind::Text as u8, "बैठक नोट्स".as_bytes()));
    assert_eq!(d.full_text(), "बैठक नोट्स");
    assert_eq!(b.spawns, 1, "one worker reused for all files");
}

#[test]
fn pdf_parses_in_sandbox() {
    let _g = lock();
    if !pdfium_available() {
        eprintln!("SKIPPED: pdfium.dll not found (set KAIRO_PDFIUM_DLL)");
        return;
    }
    let mut b = broker();
    let d = ok(b.parse_bytes(
        Kind::Pdf as u8,
        &make_pdf(&["Notice period 60 days", "Liability cap Rs 50 lakh"]),
    ));
    assert_eq!(d.sections.len(), 2);
    assert_eq!(d.sections[1].page, Some(2));
    assert!(d.sections[0].text.contains("Notice period 60 days"));
    assert!(matches!(
        b.parse_bytes(Kind::Pdf as u8, b"%PDF-1.7 garbage"),
        Err(ParseError::Rejected(_))
    ));
}

#[test]
fn hostile_files_are_rejected_without_killing_the_worker() {
    let _g = lock();
    let mut b = broker();
    for (name, kind, bytes) in [
        ("zip bomb", Kind::Docx, fixtures::zip_bomb()),
        ("XXE", Kind::Docx, fixtures::docx_xxe()),
        ("not a zip", Kind::Xlsx, b"PK\x03\x04 nope".to_vec()),
        ("binary as text", Kind::Text, vec![0u8; 4096]),
    ] {
        match b.parse_bytes(kind as u8, &bytes) {
            Err(ParseError::Rejected(_)) => {}
            other => panic!("{name}: expected Rejected, got {other:?}"),
        }
    }
    assert_eq!(b.spawns, 1, "rejections must not restart the worker");
}

#[cfg(debug_assertions)]
#[test]
fn crash_and_hang_are_contained_and_recovered() {
    let _g = lock();
    let mut cfg = BrokerConfig::new(worker());
    cfg.base_timeout = Duration::from_secs(2);
    let mut b = Broker::new(cfg).unwrap();
    assert!(
        matches!(b.parse_bytes(0xFE, b""), Err(ParseError::Crashed(_))),
        "simulated crash"
    );
    ok(b.parse_bytes(Kind::Text as u8, b"after crash"));
    assert!(
        matches!(b.parse_bytes(0xFD, b""), Err(ParseError::Timeout(_))),
        "simulated hang"
    );
    ok(b.parse_bytes(Kind::Text as u8, b"after hang"));
    assert_eq!(b.spawns, 3, "worker restarted after crash and after hang");
}

#[test]
fn recycles_worker_after_n_files() {
    let _g = lock();
    let mut cfg = BrokerConfig::new(worker());
    cfg.recycle_after = 3;
    let mut b = Broker::new(cfg).unwrap();
    for i in 0..7 {
        ok(b.parse_bytes(Kind::Text as u8, format!("file {i}").as_bytes()));
    }
    assert_eq!(b.spawns, 3, "7 files with recycle_after=3 → 3 workers");
}

#[test]
fn parse_file_uses_guarded_open_and_size_limit() {
    let _g = lock();
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("memo.docx");
    std::fs::write(&p, fixtures::docx(&[("hello from disk", None)])).unwrap();
    let mut cfg = BrokerConfig::new(worker());
    cfg.max_file_size = 1 << 20;
    let mut b = Broker::new(cfg).unwrap();
    assert!(ok(b.parse_file(&p)).full_text().contains("hello from disk"));
    let big = d.path().join("big.txt");
    std::fs::write(&big, vec![b'a'; (1 << 20) + 1]).unwrap();
    assert!(matches!(b.parse_file(&big), Err(ParseError::TooLarge)));
    assert!(matches!(
        b.parse_file(&d.path().join("x.exe")),
        Err(ParseError::Unsupported)
    ));
}

#[test]
fn screenshot_and_sampled_video_text_are_searchable() {
    let _g = lock();
    let Some(model_dir) = std::env::var_os("KAIRO_OCR_FIXTURE_MODELS").map(PathBuf::from) else {
        eprintln!("SKIPPED: set KAIRO_OCR_FIXTURE_MODELS to the pinned OCR fixture assets");
        return;
    };
    let Some(media_dir) = std::env::var_os("KAIRO_OCR_FIXTURE_MEDIA").map(PathBuf::from) else {
        eprintln!("SKIPPED: set KAIRO_OCR_FIXTURE_MEDIA to synthetic image/video fixtures");
        return;
    };

    let cfg = BrokerConfig::new(worker()).with_ocr_model_dir(Some(model_dir));
    let mut broker = Broker::new(cfg).expect("sandboxed OCR broker");
    let screenshot = std::fs::read(media_dir.join("screenshot.png")).expect("synthetic screenshot");
    let image = ok(broker.parse_bytes(Kind::Image as u8, &screenshot));
    assert!(
        image
            .full_text()
            .to_lowercase()
            .contains("cloud engineering")
    );

    let video = std::fs::read(media_dir.join("screenshot.mp4")).expect("synthetic video");
    let video = ok(broker.parse_bytes(Kind::Video as u8, &video));
    assert!(
        video
            .full_text()
            .to_lowercase()
            .contains("cloud engineering")
    );
    assert!(video.sections.iter().any(|section| {
        section
            .heading
            .as_deref()
            .is_some_and(|heading| heading.starts_with("Frame at "))
    }));
}
