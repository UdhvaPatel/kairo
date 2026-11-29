//! Stable-toolchain mutation fuzzing of the in-process parsers (runs in every `cargo test`).
//!
//! Two kinds of mutation:
//! - raw: bit flips, byte overwrites, truncation, insertion, duplication on the whole file
//! - structure-aware: mutate the XML *inside* the archive and re-zip it, so mutations reach the
//!   XML parsers instead of failing the zip CRC check
//!
//! Every input must return Ok/Err quickly. Panics are caught and counted: our own parsers must
//! never panic; third-party crates (calamine) are reported but contained by the worker's
//! `catch_unwind` and the sandbox anyway.
//!
//! Iterations: `KAIRO_FUZZ_ITERS` (default 300 per format and mode).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kairo_parse::Kind;
use kairo_parse::formats::{self, fixtures};
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

const SPICY: &[&[u8]] = &[
    b"<!DOCTYPE x [<!ENTITY a \"aaaa\">]>",
    b"&a;",
    b"<w:t>",
    b"</w:p>",
    b"<a:t>",
    b"\xff\xfe",
    b"\x00\x00\x00",
    b"<![CDATA[",
    b"&#xFFFF;",
    b"<c r=\"ZZZ99999999\" t=\"s\"><v>999999</v></c>",
    b"<row r=\"4294967296\">",
];

fn mutate(rng: &mut Rng, input: &[u8]) -> Vec<u8> {
    let mut v = input.to_vec();
    for _ in 0..1 + rng.below(4) {
        match rng.below(6) {
            0 if !v.is_empty() => {
                let i = rng.below(v.len());
                v[i] ^= 1 << rng.below(8);
            }
            1 if !v.is_empty() => {
                let i = rng.below(v.len());
                v[i] = rng.next() as u8;
            }
            2 => v.truncate(rng.below(v.len() + 1)),
            3 => {
                let i = rng.below(v.len() + 1);
                let s = SPICY[rng.below(SPICY.len())];
                v.splice(i..i, s.iter().copied());
            }
            4 if !v.is_empty() => {
                let a = rng.below(v.len());
                let b = (a + rng.below(256)).min(v.len());
                let chunk = v[a..b].to_vec();
                let i = rng.below(v.len() + 1);
                v.splice(i..i, chunk);
            }
            _ => {
                let i = rng.below(v.len() + 1);
                v.insert(i, rng.next() as u8);
            }
        }
    }
    v
}

fn iters() -> usize {
    std::env::var("KAIRO_FUZZ_ITERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300)
}

/// Returns (panics, slowest call).
fn run(kind: Kind, inputs: impl Iterator<Item = Vec<u8>>) -> (usize, Duration) {
    let prev = std::panic::take_hook();
    if std::env::var_os("KAIRO_FUZZ_SHOW").is_some() {
        std::panic::set_hook(Box::new(|info| eprintln!("PANIC: {info}")));
    } else {
        std::panic::set_hook(Box::new(|_| {})); // keep test output readable
    }
    let mut panics = 0;
    let mut slowest = Duration::ZERO;
    for input in inputs {
        let t = Instant::now();
        if std::panic::catch_unwind(|| formats::parse_non_pdf(kind, &input)).is_err() {
            panics += 1;
        }
        slowest = slowest.max(t.elapsed());
    }
    std::panic::set_hook(prev);
    (panics, slowest)
}

/// Wraps mutated inner XML back into a valid archive.
type Rezip<'a> = &'a dyn Fn(&[u8]) -> Vec<u8>;

fn check(
    name: &str,
    kind: Kind,
    seeds: Vec<Vec<u8>>,
    rezip: Option<Rezip<'_>>,
    xml_seed: &[u8],
    allow_panics: bool,
) {
    let n = iters();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ name.len() as u64);
    let raw: Vec<Vec<u8>> = (0..n)
        .map(|i| mutate(&mut rng, &seeds[i % seeds.len()]))
        .collect();
    let (p1, s1) = run(kind, raw.into_iter());
    let (p2, s2) = match rezip {
        Some(f) => {
            let structured: Vec<Vec<u8>> = (0..n).map(|_| f(&mutate(&mut rng, xml_seed))).collect();
            run(kind, structured.into_iter())
        }
        None => (0, Duration::ZERO),
    };
    eprintln!(
        "{name}: {n} raw + {n} structure-aware inputs, panics {p1}+{p2}, slowest {:?}",
        s1.max(s2)
    );
    if !allow_panics {
        assert_eq!(p1 + p2, 0, "{name}: parser panicked on fuzzed input");
    }
    assert!(
        s1.max(s2) < Duration::from_secs(2),
        "{name}: a single input took {:?}",
        s1.max(s2)
    );
}

#[test]
fn fuzz_docx() {
    let seed = fixtures::docx(&[
        ("Title", Some("Heading1")),
        ("Body text with &amp; entity", None),
    ]);
    let xml = br#"<w:document xmlns:w="w"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>T</w:t></w:r></w:p><w:p><w:r><w:t>body</w:t><w:tab/><w:br/></w:r></w:p></w:body></w:document>"#;
    let rezip = |x: &[u8]| fixtures::zip_of(&[("word/document.xml", x)]);
    check(
        "docx",
        Kind::Docx,
        vec![seed, fixtures::docx_xxe()],
        Some(&rezip),
        xml,
        false,
    );
}

#[test]
fn fuzz_pptx() {
    let seed = fixtures::pptx(&["one", "two"]);
    let xml = br#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>slide</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
    let rezip =
        |x: &[u8]| fixtures::zip_of(&[("ppt/slides/slide1.xml", x), ("ppt/slides/slide2.xml", x)]);
    check("pptx", Kind::Pptx, vec![seed], Some(&rezip), xml, false);
}

#[test]
fn fuzz_xlsx() {
    let seed = fixtures::xlsx("S", &[&["a", "1"], &["b", "2"]]);
    // Structure-aware: mutate the worksheet XML inside an otherwise valid workbook.
    let base = seed.clone();
    let rezip = move |x: &[u8]| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(base.as_slice())).unwrap();
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut data).unwrap();
            let name = f.name().unwrap().to_string();
            entries.push((
                name.clone(),
                if name == "xl/worksheets/sheet1.xml" {
                    x.to_vec()
                } else {
                    data
                },
            ));
        }
        let refs: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_slice()))
            .collect();
        fixtures::zip_of(&refs)
    };
    let xml = br#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>a</t></is></c><c r="B1"><v>1</v></c></row></sheetData></worksheet>"#;
    // xlsx_guard validates sheets before calamine (fuzzing found 2 calamine panics): zero allowed now.
    check("xlsx", Kind::Xlsx, vec![seed], Some(&rezip), xml, false);
}

#[test]
fn fuzz_text() {
    let seeds = vec![
        "नमस्ते Kairo\r\nline 2".as_bytes().to_vec(),
        vec![0xFF, 0xFE, b'h', 0, b'i', 0],
        vec![0xEF, 0xBB, 0xBF, b'x'],
    ];
    check("text", Kind::Text, seeds, None, b"", false);
}
