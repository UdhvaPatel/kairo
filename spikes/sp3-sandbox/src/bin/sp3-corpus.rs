//! Generates normal and malicious test documents for SP-3.
//! Usage: sp3-corpus <out_dir>

use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

fn pdf_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// Minimal valid PDF with one Helvetica text line per page.
fn make_pdf(pages: &[String], extra_catalog: &str) -> Vec<u8> {
    let n = pages.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + i * 2)).collect();
    let mut objs = vec![
        format!("<< /Type /Catalog /Pages 2 0 R {extra_catalog} >>"),
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    for (i, text) in pages.iter().enumerate() {
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            5 + i * 2
        ));
        let stream = format!("BT /F1 12 Tf 72 720 Td ({}) Tj ET", pdf_escape(text));
        objs.push(format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ));
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::with_capacity(objs.len());
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn make_docx(document_xml: &[u8]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        z.start_file("[Content_Types].xml", opt).unwrap();
        z.write_all(br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#).unwrap();
        z.start_file("word/document.xml", opt).unwrap();
        z.write_all(document_xml).unwrap();
        z.finish().unwrap();
    }
    buf.into_inner()
}

fn docx_body(paragraphs: &[String]) -> Vec<u8> {
    let mut x = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for p in paragraphs {
        x.push_str(&format!("<w:p><w:r><w:t>{p}</w:t></w:r></w:p>"));
    }
    x.push_str("</w:body></w:document>");
    x.into_bytes()
}

fn write(dir: &Path, name: &str, data: &[u8]) {
    std::fs::write(dir.join(name), data).unwrap();
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "corpus".into());
    let normal = Path::new(&out).join("normal");
    let bad = Path::new(&out).join("malicious");
    std::fs::create_dir_all(&normal).unwrap();
    std::fs::create_dir_all(&bad).unwrap();

    // ---- normal documents
    for i in 0..20 {
        let pages: Vec<String> = (0..=(i % 5))
            .map(|p| {
                format!(
                    "Contract {i} page {p}: notice period {} days, liability cap Rs {} lakh.",
                    30 + p * 15,
                    10 + i
                )
            })
            .collect();
        write(
            &normal,
            &format!("contract_{i:02}.pdf"),
            &make_pdf(&pages, ""),
        );
    }
    for i in 0..10 {
        let paras: Vec<String> = (0..5)
            .map(|p| format!("Memo {i} paragraph {p}: invoice INV-2025-{i:04} approved."))
            .collect();
        write(
            &normal,
            &format!("memo_{i:02}.docx"),
            &make_docx(&docx_body(&paras)),
        );
    }

    // ---- malicious / malformed documents
    let valid = make_pdf(&["hello".to_string()], "");
    write(&bad, "pdf_empty.pdf", b"");
    write(&bad, "pdf_truncated.pdf", &valid[..valid.len() / 2]);
    let mut garbage = b"%PDF-1.7\n".to_vec();
    let mut x: u32 = 2463534242;
    for _ in 0..200_000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        garbage.push((x & 0xff) as u8);
    }
    write(&bad, "pdf_garbage.pdf", &garbage);
    let deep = format!("/Deep {}{}", "[".repeat(200_000), "]".repeat(200_000));
    write(
        &bad,
        "pdf_deep_nesting.pdf",
        &make_pdf(&["deep".to_string()], &deep),
    );
    let many: Vec<String> = (0..20_000).map(|p| format!("page {p}")).collect();
    write(&bad, "pdf_20000_pages.pdf", &make_pdf(&many, ""));

    write(
        &bad,
        "docx_not_zip.docx",
        b"PK\x03\x04 this is not really a zip file",
    );
    write(&bad, "docx_missing_document.docx", &{
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        z.start_file("readme.txt", SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"no document.xml here").unwrap();
        z.finish().unwrap();
        buf.into_inner()
    });
    let xxe = br#"<?xml version="1.0"?><!DOCTYPE w [<!ENTITY xxe SYSTEM "file:///C:/Windows/win.ini">]><w:document xmlns:w="x"><w:body><w:p><w:r><w:t>&xxe;</w:t></w:r></w:p></w:body></w:document>"#;
    write(&bad, "docx_xxe.docx", &make_docx(xxe));
    let mut lol = String::from(r#"<?xml version="1.0"?><!DOCTYPE lolz [<!ENTITY lol "lol">"#);
    for i in 1..=9 {
        let prev = if i == 1 {
            "lol".to_string()
        } else {
            format!("lol{}", i - 1)
        };
        lol.push_str(&format!(
            "<!ENTITY lol{i} \"{}\">",
            format!("&{prev};").repeat(10)
        ));
    }
    lol.push_str(r#"]><w:document xmlns:w="x"><w:body><w:p><w:r><w:t>&lol9;</w:t></w:r></w:p></w:body></w:document>"#);
    write(&bad, "docx_billion_laughs.docx", &make_docx(lol.as_bytes()));
    // Zip bomb: 1 GiB of spaces compresses to ~1 MB.
    {
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        z.start_file(
            "word/document.xml",
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )
        .unwrap();
        let chunk = vec![b' '; 1 << 20];
        for _ in 0..1024 {
            z.write_all(&chunk).unwrap();
        }
        z.finish().unwrap();
        write(&bad, "docx_zip_bomb_1gb.docx", &buf.into_inner());
    }
    println!("corpus written to {out}");
}
