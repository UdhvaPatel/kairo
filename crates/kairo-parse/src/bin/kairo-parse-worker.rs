//! kairo-parse-worker: runs inside the AppContainer sandbox (ADR-0006).
//!
//! Reads frames `[kind][bytes]` from stdin, replies with JSON `Reply` frames on stdout.
//! Never opens files or sockets. PDFium is loaded once from the worker's own folder.

use kairo_parse::protocol::{Reply, read_frame, write_frame};
use kairo_parse::{Kind, ParsedDoc, Section, formats};
use pdfium_render::prelude::*;
use std::path::PathBuf;

/// Debug builds only: tags that simulate a parser crash / hang, to test broker recovery.
#[cfg(debug_assertions)]
const TEST_CRASH: u8 = 0xFE;
#[cfg(debug_assertions)]
const TEST_HANG: u8 = 0xFD;

fn load_pdfium() -> Result<Pdfium, String> {
    let dir = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or("no exe dir")?;
    let bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&dir))
        .map_err(|e| format!("PDF support unavailable (pdfium.dll not loaded: {e:?})"))?;
    Ok(Pdfium::new(bindings))
}

fn parse_pdf(pdfium: &Pdfium, bytes: &[u8]) -> Result<ParsedDoc, String> {
    let doc = pdfium
        .load_pdf_from_byte_slice(bytes, None)
        .map_err(|e| format!("not a readable PDF: {e:?}"))?;
    let mut sections = Vec::new();
    let mut warnings = Vec::new();
    let mut used = 0usize;
    for (i, page) in doc.pages().iter().enumerate() {
        let text = page.text().map(|t| t.all()).unwrap_or_default();
        used += text.len();
        if used > formats::MAX_TEXT_BYTES {
            warnings.push(format!(
                "text truncated at {} MB",
                formats::MAX_TEXT_BYTES >> 20
            ));
            break;
        }
        sections.push(Section {
            page: Some(i as u32 + 1),
            heading: None,
            text,
        });
    }
    Ok(ParsedDoc {
        kind: Kind::Pdf,
        sections,
        warnings,
    })
}

fn main() {
    #[cfg(windows)]
    // SAFETY: only changes this process's error-dialog behavior (no crash popups).
    #[allow(unsafe_code)]
    unsafe {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode,
        };
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    }
    #[cfg(windows)]
    let media = std::env::var_os("KAIRO_OCR_MODEL_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| "Screen text recognition isn't installed.".to_string())
        .and_then(|dir| kairo_parse::media::LocalOcr::new(&dir));
    let pdfium = load_pdfium();
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    while let Ok(req) = read_frame(&mut stdin) {
        let Some((&tag, body)) = req.split_first() else {
            continue;
        };
        #[cfg(debug_assertions)]
        {
            if tag == TEST_CRASH {
                std::process::abort();
            }
            if tag == TEST_HANG {
                loop {
                    std::hint::spin_loop();
                }
            }
        }
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match Kind::from_tag(tag) {
                Some(Kind::Pdf) => match &pdfium {
                    Ok(p) => parse_pdf(p, body),
                    Err(e) => Err(e.clone()),
                },
                Some(Kind::Image) => {
                    #[cfg(windows)]
                    {
                        match &media {
                            Ok(parser) => parser.parse_image(body),
                            Err(e) => Err(e.clone()),
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        Err("local image OCR is supported on Windows only".into())
                    }
                }
                Some(Kind::Video) => {
                    #[cfg(windows)]
                    {
                        match &media {
                            Ok(parser) => parser.parse_video(body),
                            Err(e) => Err(e.clone()),
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        Err("local video OCR is supported on Windows only".into())
                    }
                }
                Some(kind) => formats::parse_non_pdf(kind, body),
                None => Err("unknown document kind".into()),
            }));
        let reply = match result {
            Ok(Ok(doc)) => Reply::Ok(doc),
            Ok(Err(why)) => Reply::Rejected(why),
            Err(_) => Reply::Rejected("parser panicked (caught)".into()),
        };
        let Ok(json) = serde_json::to_vec(&reply) else {
            break;
        };
        if write_frame(&mut stdout, &json).is_err() {
            break;
        }
    }
}
