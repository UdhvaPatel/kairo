//! Pure document parsers: bytes in, [`ParsedDoc`] out. No file system, no network.
//!
//! Hardening (ADR-0006):
//! - every OOXML file passes [`zip_guard`] first (entry count, declared sizes, ratio)
//! - XML with a DOCTYPE is rejected (blocks XXE and entity-expansion bombs)
//! - every read is capped with `take()`, whatever the archive claims
//! - extracted text is capped at [`MAX_TEXT_BYTES`]

use crate::{Kind, ParsedDoc, Section};
use quick_xml::events::Event;
use std::io::{Cursor, Read};

pub const MAX_TEXT_BYTES: usize = 20 << 20;
const MAX_ZIP_ENTRIES: usize = 10_000;
const MAX_ENTRY_BYTES: u64 = 100 << 20;
const MAX_TOTAL_BYTES: u64 = 300 << 20;
const MAX_RATIO: u64 = 200;

pub type Result<T> = std::result::Result<T, String>;

/// Reject zip bombs before any parser sees the archive.
pub fn zip_guard(bytes: &[u8]) -> Result<()> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("not a valid Office file (zip): {e}"))?;
    if z.len() > MAX_ZIP_ENTRIES {
        return Err(format!("too many entries in archive ({})", z.len()));
    }
    let mut total = 0u64;
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|e| format!("zip: {e}"))?;
        let (size, comp) = (f.size(), f.compressed_size().max(1));
        if size > MAX_ENTRY_BYTES {
            return Err(format!(
                "archive entry too large when decompressed ({size} bytes)"
            ));
        }
        if size > (1 << 20) && size / comp > MAX_RATIO {
            return Err(format!(
                "suspicious compression ratio ({}:1), possible zip bomb",
                size / comp
            ));
        }
        total += size;
    }
    if total > MAX_TOTAL_BYTES {
        return Err(format!(
            "archive too large when decompressed ({total} bytes)"
        ));
    }
    Ok(())
}

fn read_entry(z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Vec<u8>> {
    let f = z.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let mut out = Vec::new();
    f.take(MAX_ENTRY_BYTES + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("{name}: {e}"))?;
    if out.len() as u64 > MAX_ENTRY_BYTES {
        return Err(format!("{name}: decompressed size exceeds limit"));
    }
    Ok(out)
}

fn local_name(qname: &str) -> &str {
    qname.rsplit(':').next().unwrap_or(qname)
}

/// Entry names of an archive. A name the zip crate can't decode is an error, not skipped:
/// a guard must never miss an entry the parser could still read.
fn entry_names(z: &zip::ZipArchive<Cursor<&[u8]>>) -> Result<Vec<String>> {
    z.file_names()
        .map(|n| n.map(|n| n.to_string()).map_err(|e| format!("zip: {e}")))
        .collect()
}

/// An entity or character reference inside text (`&amp;`, `&#x20B9;`). quick-xml reports
/// these as separate events. Only the five predefined entities and character references are
/// accepted; anything else would need a DTD, which we reject.
fn resolve_ref(r: &quick_xml::events::BytesRef<'_>) -> Result<char> {
    if let Some(c) = r
        .resolve_char_ref()
        .map_err(|e| format!("XML entity rejected: {e}"))?
    {
        return Ok(c);
    }
    match r.as_ref() {
        "amp" => Ok('&'),
        "lt" => Ok('<'),
        "gt" => Ok('>'),
        "apos" => Ok('\''),
        "quot" => Ok('"'),
        other => Err(format!("XML entity rejected: unknown entity &{other};")),
    }
}

struct Capped {
    warnings: Vec<String>,
    used: usize,
}

impl Capped {
    fn new() -> Self {
        Self {
            warnings: Vec::new(),
            used: 0,
        }
    }
    /// Append respecting the global text cap; returns false once the cap is hit.
    fn push(&mut self, dst: &mut String, s: &str) -> bool {
        if self.used + s.len() > MAX_TEXT_BYTES {
            if self.warnings.is_empty() {
                self.warnings
                    .push(format!("text truncated at {} MB", MAX_TEXT_BYTES >> 20));
            }
            return false;
        }
        self.used += s.len();
        dst.push_str(s);
        true
    }
}

/// Collect text runs from WordprocessingML / DrawingML XML.
/// `text_tag`: local name of the run element ("t"). Paragraph element: "p".
/// Calls `on_paragraph(text, style)` at the end of each paragraph.
fn walk_paragraphs(
    xml: &[u8],
    mut on_paragraph: impl FnMut(String, Option<String>) -> bool,
) -> Result<()> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut in_t = false;
    let mut para = String::new();
    let mut style: Option<String> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_)) => {
                return Err("DOCTYPE not allowed (XXE / entity expansion blocked)".into());
            }
            Ok(Event::Start(e)) => match local_name(e.name().as_ref()) {
                "t" => in_t = true,
                "p" => {
                    para.clear();
                    style = None;
                }
                _ => {}
            },
            Ok(Event::Empty(e)) => match local_name(e.name().as_ref()) {
                "pStyle" => {
                    for a in e.attributes().flatten() {
                        if local_name(a.key.as_ref()) == "val" {
                            style = Some(a.value.to_string());
                        }
                    }
                }
                "tab" => para.push('\t'),
                "br" | "cr" => para.push('\n'),
                _ => {}
            },
            Ok(Event::End(e)) => match local_name(e.name().as_ref()) {
                "t" => in_t = false,
                "p" if !on_paragraph(std::mem::take(&mut para), style.take()) => {
                    return Ok(());
                }
                _ => {}
            },
            Ok(Event::Text(t)) if in_t => para.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) if in_t => para.push(resolve_ref(&r)?),
            Ok(Event::GeneralRef(r)) => {
                resolve_ref(&r)?;
            }
            Ok(Event::Eof) => return Ok(()),
            Err(e) => return Err(format!("XML error: {e}")),
            _ => {}
        }
        buf.clear();
    }
}

pub fn parse_docx(bytes: &[u8]) -> Result<ParsedDoc> {
    zip_guard(bytes)?;
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("zip: {e}"))?;
    let xml = read_entry(&mut z, "word/document.xml")?;
    let mut cap = Capped::new();
    let mut sections = vec![Section {
        page: None,
        heading: None,
        text: String::new(),
    }];
    walk_paragraphs(&xml, |text, style| {
        let is_heading = style
            .as_deref()
            .is_some_and(|s| s.to_ascii_lowercase().starts_with("heading") || s == "Title");
        if is_heading && !text.trim().is_empty() {
            sections.push(Section {
                page: None,
                heading: Some(text.trim().to_string()),
                text: String::new(),
            });
            true
        } else if let Some(cur) = sections.last_mut() {
            let ok = cap.push(&mut cur.text, &text);
            ok && cap.push(&mut cur.text, "\n")
        } else {
            true
        }
    })?;
    sections.retain(|s| s.heading.is_some() || !s.text.trim().is_empty());
    Ok(ParsedDoc {
        kind: Kind::Docx,
        sections,
        warnings: cap.warnings,
    })
}

pub fn parse_pptx(bytes: &[u8]) -> Result<ParsedDoc> {
    zip_guard(bytes)?;
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("zip: {e}"))?;
    let mut slides: Vec<(u32, String)> = entry_names(&z)?
        .into_iter()
        .filter_map(|n| {
            let num = n
                .strip_prefix("ppt/slides/slide")?
                .strip_suffix(".xml")?
                .parse()
                .ok()?;
            Some((num, n))
        })
        .collect();
    slides.sort();
    let mut cap = Capped::new();
    let mut sections = Vec::new();
    for (num, name) in slides {
        let xml = read_entry(&mut z, &name)?;
        let mut text = String::new();
        walk_paragraphs(&xml, |p, _| {
            if p.trim().is_empty() {
                return true;
            }
            cap.push(&mut text, &p) && cap.push(&mut text, "\n")
        })?;
        sections.push(Section {
            page: Some(num),
            heading: None,
            text,
        });
    }
    Ok(ParsedDoc {
        kind: Kind::Pptx,
        sections,
        warnings: cap.warnings,
    })
}

const XLSX_MAX_ROW: u64 = 1_048_576;
const XLSX_MAX_COL: u64 = 16_384;
/// calamine allocates sheets densely (rows x cols); cap the area it may allocate.
const XLSX_MAX_CELLS: u64 = 5_000_000;

/// Parse an A1-style reference ("BC12"); None if malformed or outside Excel's limits.
fn a1_ref(r: &[u8]) -> Option<(u64, u64)> {
    let split = r.iter().position(|b| b.is_ascii_digit())?;
    let (letters, digits) = r.split_at(split);
    if letters.is_empty() || letters.len() > 3 || digits.is_empty() || digits.len() > 7 {
        return None;
    }
    let mut col = 0u64;
    for &c in letters {
        if !c.is_ascii_uppercase() {
            return None;
        }
        col = col * 26 + (c - b'A' + 1) as u64;
    }
    let mut row = 0u64;
    for &d in digits {
        if !d.is_ascii_digit() {
            return None;
        }
        row = row * 10 + (d - b'0') as u64;
    }
    ((1..=XLSX_MAX_ROW).contains(&row) && (1..=XLSX_MAX_COL).contains(&col)).then_some((row, col))
}

/// Validate worksheets before calamine sees them. Guards against calamine 0.30.1 bugs found by
/// our fuzzer (kept with 0.38 as defense in depth; RUSTSEC-2026-0436 shows the reader still
/// gets malformed-input bugs): integer overflow on huge cell references (silent wrap in release builds, which can
/// cause a huge dense allocation) and unchecked shared-string indexes (panic).
fn xlsx_guard(bytes: &[u8]) -> Result<()> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("zip: {e}"))?;
    let shared = match read_entry(&mut z, "xl/sharedStrings.xml") {
        Ok(xml) => {
            let mut r = quick_xml::Reader::from_reader(xml.as_slice());
            let (mut buf, mut n) = (Vec::new(), 0u64);
            loop {
                match r.read_event_into(&mut buf) {
                    Ok(Event::Start(e)) | Ok(Event::Empty(e))
                        if local_name(e.name().as_ref()) == "si" =>
                    {
                        n += 1
                    }
                    Ok(Event::Eof) => break,
                    Err(e) => return Err(format!("sharedStrings: {e}")),
                    _ => {}
                }
                buf.clear();
            }
            n
        }
        Err(_) => 0,
    };
    let sheets: Vec<String> = entry_names(&z)?
        .into_iter()
        .filter(|n| n.starts_with("xl/worksheets/") && n.ends_with(".xml"))
        .collect();
    for name in sheets {
        let xml = read_entry(&mut z, &name)?;
        let mut r = quick_xml::Reader::from_reader(xml.as_slice());
        let mut buf = Vec::new();
        let (mut max_row, mut max_col) = (0u64, 0u64);
        let mut shared_cell = false;
        let mut in_v = false;
        loop {
            match r.read_event_into(&mut buf) {
                Ok(Event::Start(e)) | Ok(Event::Empty(e)) => match local_name(e.name().as_ref()) {
                    "row" => {
                        for a in e.attributes().flatten() {
                            if local_name(a.key.as_ref()) == "r" {
                                let row: u64 = a.value.parse().map_err(|_| "invalid row number")?;
                                if row == 0 || row > XLSX_MAX_ROW {
                                    return Err(format!("row number out of range ({row})"));
                                }
                                max_row = max_row.max(row);
                            }
                        }
                    }
                    "c" => {
                        shared_cell = false;
                        for a in e.attributes().flatten() {
                            match local_name(a.key.as_ref()) {
                                "r" => {
                                    let (row, col) = a1_ref(a.value.as_bytes())
                                        .ok_or("invalid cell reference")?;
                                    max_row = max_row.max(row);
                                    max_col = max_col.max(col);
                                }
                                "t" => shared_cell = a.value == "s",
                                _ => {}
                            }
                        }
                    }
                    "v" => in_v = true,
                    _ => {}
                },
                Ok(Event::End(e)) if local_name(e.name().as_ref()) == "v" => in_v = false,
                Ok(Event::Text(t)) if in_v && shared_cell => {
                    let idx: u64 = t
                        .trim()
                        .parse()
                        .map_err(|_| "invalid shared string index")?;
                    if idx >= shared {
                        return Err(format!(
                            "shared string index {idx} out of range ({shared} strings)"
                        ));
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(format!("{name}: {e}")),
                _ => {}
            }
            buf.clear();
        }
        if max_row.saturating_mul(max_col) > XLSX_MAX_CELLS {
            return Err(format!(
                "sheet area too large ({max_row} rows x {max_col} columns)"
            ));
        }
    }
    Ok(())
}

pub fn parse_xlsx(bytes: &[u8]) -> Result<ParsedDoc> {
    use calamine::{Reader, Xlsx};
    zip_guard(bytes)?;
    // Reject DOCTYPE in the workbook parts calamine will read.
    {
        let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("zip: {e}"))?;
        let names: Vec<String> = entry_names(&z)?
            .into_iter()
            .filter(|n| n.ends_with(".xml"))
            .collect();
        for n in names {
            let xml = read_entry(&mut z, &n)?;
            if xml.windows(9).any(|w| w.eq_ignore_ascii_case(b"<!DOCTYPE")) {
                return Err("DOCTYPE not allowed (XXE / entity expansion blocked)".into());
            }
        }
    }
    xlsx_guard(bytes)?;
    let mut wb: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(|e| format!("xlsx: {e}"))?;
    let mut cap = Capped::new();
    let mut sections = Vec::new();
    for name in wb.sheet_names().to_vec() {
        let Ok(range) = wb.worksheet_range(&name) else {
            continue;
        };
        let mut text = String::new();
        'rows: for row in range.rows() {
            let line = row
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join("\t");
            if line.trim().is_empty() {
                continue;
            }
            if !(cap.push(&mut text, &line) && cap.push(&mut text, "\n")) {
                break 'rows;
            }
        }
        sections.push(Section {
            page: None,
            heading: Some(name),
            text,
        });
    }
    Ok(ParsedDoc {
        kind: Kind::Xlsx,
        sections,
        warnings: cap.warnings,
    })
}

/// Plain text (TXT, MD, CSV…): UTF-8 or UTF-16 with BOM; binary content is rejected.
pub fn parse_text(bytes: &[u8]) -> Result<ParsedDoc> {
    let text = if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let u: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let u: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u)
    } else {
        let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        let sample = &b[..b.len().min(8192)];
        if sample.iter().filter(|&&c| c == 0).count() > sample.len() / 100 + 1 {
            return Err("looks like a binary file, not text".into());
        }
        String::from_utf8_lossy(b).into_owned()
    };
    let mut warnings = Vec::new();
    let text = if text.len() > MAX_TEXT_BYTES {
        warnings.push(format!("text truncated at {} MB", MAX_TEXT_BYTES >> 20));
        let mut end = MAX_TEXT_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text[..end].to_string()
    } else {
        text
    };
    Ok(ParsedDoc {
        kind: Kind::Text,
        sections: vec![Section {
            page: None,
            heading: None,
            text,
        }],
        warnings,
    })
}

/// Parse any non-PDF kind (PDF needs PDFium and is handled in the worker).
pub fn parse_non_pdf(kind: Kind, bytes: &[u8]) -> Result<ParsedDoc> {
    match kind {
        Kind::Docx => parse_docx(bytes),
        Kind::Pptx => parse_pptx(bytes),
        Kind::Xlsx => parse_xlsx(bytes),
        Kind::Text => parse_text(bytes),
        Kind::Pdf => Err("PDF requires the PDFium worker".into()),
        Kind::Image | Kind::Video => Err("media requires the local media worker".into()),
    }
}

/// Test and fuzz fixtures: minimal valid OOXML files built in memory.
pub mod fixtures {
    use std::io::Write;
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;

    pub fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in entries {
            if z.start_file(*name, opt).is_err() || z.write_all(data).is_err() {
                return Vec::new();
            }
        }
        let _ = z.finish();
        buf.into_inner()
    }

    pub fn docx(paragraphs: &[(&str, Option<&str>)]) -> Vec<u8> {
        let mut x = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
        );
        for (text, style) in paragraphs {
            x.push_str("<w:p>");
            if let Some(s) = style {
                x.push_str(&format!(r#"<w:pPr><w:pStyle w:val="{s}"/></w:pPr>"#));
            }
            x.push_str(&format!("<w:r><w:t>{text}</w:t></w:r></w:p>"));
        }
        x.push_str("</w:body></w:document>");
        zip_of(&[
            ("[Content_Types].xml", b"<Types/>"),
            ("word/document.xml", x.as_bytes()),
        ])
    }

    pub fn pptx(slides: &[&str]) -> Vec<u8> {
        let xmls: Vec<(String, String)> = slides
            .iter()
            .enumerate()
            .map(|(i, t)| {
                (
                    format!("ppt/slides/slide{}.xml", i + 1),
                    format!(r#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#),
                )
            })
            .collect();
        let mut entries: Vec<(&str, &[u8])> = vec![("[Content_Types].xml", b"<Types/>")];
        for (n, x) in &xmls {
            entries.push((n.as_str(), x.as_bytes()));
        }
        zip_of(&entries)
    }

    pub fn xlsx(sheet: &str, rows: &[&[&str]]) -> Vec<u8> {
        let mut data = String::new();
        for (r, row) in rows.iter().enumerate() {
            data.push_str(&format!(r#"<row r="{}">"#, r + 1));
            for (c, v) in row.iter().enumerate() {
                let col = (b'A' + c as u8) as char;
                if v.parse::<f64>().is_ok() {
                    data.push_str(&format!(r#"<c r="{col}{}"><v>{v}</v></c>"#, r + 1));
                } else {
                    data.push_str(&format!(
                        r#"<c r="{col}{}" t="inlineStr"><is><t>{v}</t></is></c>"#,
                        r + 1
                    ));
                }
            }
            data.push_str("</row>");
        }
        let ct = br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
        let rels = br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
        let wb = format!(
            r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{sheet}" sheetId="1" r:id="rId1"/></sheets></workbook>"#
        );
        let wbrels = br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;
        let ws = format!(
            r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{data}</sheetData></worksheet>"#
        );
        zip_of(&[
            ("[Content_Types].xml", ct),
            ("_rels/.rels", rels),
            ("xl/workbook.xml", wb.as_bytes()),
            ("xl/_rels/workbook.xml.rels", wbrels),
            ("xl/worksheets/sheet1.xml", ws.as_bytes()),
        ])
    }

    /// 160 MiB of spaces deflated to ~160 KB (above the 100 MB per-entry limit).
    pub fn zip_bomb() -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        if z.start_file(
            "word/document.xml",
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )
        .is_err()
        {
            return Vec::new();
        }
        let chunk = vec![b' '; 1 << 20];
        for _ in 0..160 {
            if z.write_all(&chunk).is_err() {
                return Vec::new();
            }
        }
        let _ = z.finish();
        buf.into_inner()
    }

    pub fn docx_xxe() -> Vec<u8> {
        let x = br#"<?xml version="1.0"?><!DOCTYPE w [<!ENTITY xxe SYSTEM "file:///C:/Windows/win.ini">]><w:document xmlns:w="x"><w:body><w:p><w:r><w:t>&xxe;</w:t></w:r></w:p></w:body></w:document>"#;
        zip_of(&[("word/document.xml", x)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docx_entities_are_decoded_and_unknown_ones_rejected() {
        // quick-xml >= 0.38 reports references as separate events; text must still read
        // naturally, and entities that would need a DTD must still be refused.
        let b = fixtures::docx(&[(
            "R&amp;D costs &#x20B9;5 &lt;draft&gt; &quot;Q3&quot; &apos;25 &#49;",
            None,
        )]);
        let d = parse_docx(&b).unwrap();
        assert_eq!(
            d.sections[0].text.trim(),
            "R&D costs ₹5 <draft> \"Q3\" '25 1"
        );
        let bad = fixtures::docx(&[("before &custom; after", None)]);
        let err = parse_docx(&bad).unwrap_err();
        assert!(err.contains("entity"), "{err}");
    }

    #[test]
    fn docx_with_headings() {
        let b = fixtures::docx(&[
            ("Master Services Agreement", Some("Title")),
            ("Between Kairo Demo and Sharma Traders.", None),
            ("Termination", Some("Heading1")),
            ("Either party may terminate with 60 days notice.", None),
        ]);
        let d = parse_docx(&b).unwrap();
        assert_eq!(d.sections.len(), 2);
        assert_eq!(
            d.sections[0].heading.as_deref(),
            Some("Master Services Agreement")
        );
        assert_eq!(d.sections[1].heading.as_deref(), Some("Termination"));
        assert!(d.sections[1].text.contains("60 days notice"));
    }

    #[test]
    fn pptx_slides_in_order() {
        let d = parse_pptx(&fixtures::pptx(&[
            "Q3 review",
            "Revenue up 12%",
            "Next steps",
        ]))
        .unwrap();
        let pages: Vec<_> = d.sections.iter().map(|s| s.page).collect();
        assert_eq!(pages, vec![Some(1), Some(2), Some(3)]);
        assert!(d.sections[1].text.contains("Revenue up 12%"));
    }

    #[test]
    fn xlsx_sheet_rows() {
        let b = fixtures::xlsx(
            "Invoices",
            &[&["Vendor", "Amount"], &["Sharma Traders", "125000"]],
        );
        let d = parse_xlsx(&b).unwrap();
        assert_eq!(d.sections[0].heading.as_deref(), Some("Invoices"));
        assert!(
            d.sections[0].text.contains("Sharma Traders\t125000"),
            "{:?}",
            d.sections[0].text
        );
    }

    #[test]
    fn text_encodings_and_binary() {
        assert_eq!(
            parse_text("नमस्ते Kairo".as_bytes()).unwrap().full_text(),
            "नमस्ते Kairo"
        );
        let mut u16le = vec![0xFF, 0xFE];
        for c in "hello".encode_utf16() {
            u16le.extend_from_slice(&c.to_le_bytes());
        }
        assert_eq!(parse_text(&u16le).unwrap().full_text(), "hello");
        assert!(parse_text(&[0u8, 1, 2, 0, 0, 0, 5, 0, 0, 0]).is_err());
    }

    #[test]
    fn hostile_inputs_are_rejected() {
        assert!(
            parse_docx(&fixtures::zip_bomb())
                .unwrap_err()
                .contains("too large")
        );
        assert!(
            parse_docx(&fixtures::docx_xxe())
                .unwrap_err()
                .contains("DOCTYPE")
        );
        assert!(parse_docx(b"PK\x03\x04 not really a zip").is_err());
        assert!(parse_xlsx(b"garbage").is_err());
        let lol = br#"<?xml version="1.0"?><!DOCTYPE l [<!ENTITY a "aaaa">]><worksheet/>"#;
        assert!(
            parse_xlsx(&fixtures::zip_of(&[("xl/workbook.xml", lol)]))
                .unwrap_err()
                .contains("DOCTYPE")
        );
    }

    #[test]
    fn xlsx_guard_blocks_calamine_bugs_found_by_fuzzing() {
        let sheet = |cells: &str| {
            let good = fixtures::xlsx("S", &[&["a"]]);
            let mut z = zip::ZipArchive::new(Cursor::new(good.as_slice())).unwrap();
            let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
            for i in 0..z.len() {
                let mut f = z.by_index(i).unwrap();
                let mut d = Vec::new();
                f.read_to_end(&mut d).unwrap();
                let n = f.name().unwrap().to_string();
                if n == "xl/worksheets/sheet1.xml" {
                    d = format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{cells}</sheetData></worksheet>"#).into_bytes();
                }
                entries.push((n, d));
            }
            let refs: Vec<(&str, &[u8])> = entries
                .iter()
                .map(|(n, d)| (n.as_str(), d.as_slice()))
                .collect();
            fixtures::zip_of(&refs)
        };
        // integer overflow in calamine's cell-reference parser
        assert!(
            parse_xlsx(&sheet(
                r#"<row r="1"><c r="A99999999999"><v>1</v></c></row>"#
            ))
            .is_err()
        );
        // unchecked shared-string index
        assert!(
            parse_xlsx(&sheet(
                r#"<row r="1"><c r="A1" t="s"><v>999999</v></c></row>"#
            ))
            .unwrap_err()
            .contains("out of range")
        );
        // dense-allocation bomb: two far-apart cells
        let far = r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576"><v>1</v></c></row>"#;
        assert!(parse_xlsx(&sheet(far)).unwrap_err().contains("too large"));
        assert_eq!(a1_ref(b"XFD1048576"), Some((1_048_576, 16_384)));
        assert_eq!(a1_ref(b"XFE1"), None);
    }
}
