//! Structure-aware chunking (README §9.1 steps 7–8).
//!
//! - Never crosses a section boundary (page, slide, sheet, heading section): citations stay exact.
//! - Inside a section: packs whole paragraphs up to the target size; splits an oversized
//!   paragraph at sentence ends (`.`, `?`, `!`, Hindi/Devanagari danda `।`); hard-splits only as
//!   a last resort, with overlap so no sentence is lost at the cut.
//! - Every chunk gets a context header, e.g. `[acme_msa.pdf › Termination › p.4]`, which is
//!   indexed with the text (better retrieval) and shown with citations.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use kairo_parse::{ParsedDoc, Section};

#[derive(Debug, Clone)]
pub struct ChunkerConfig {
    /// Aim for chunks of about this many characters (~600 tokens).
    pub target_chars: usize,
    /// Never exceed this (except a single unsplittable token run, which is hard-cut).
    pub max_chars: usize,
    /// Overlap used only for hard splits.
    pub overlap_chars: usize,
}

impl Default for ChunkerConfig {
    fn default() -> Self {
        Self {
            target_chars: 2400,
            max_chars: 3200,
            overlap_chars: 300,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub ord: u32,
    pub text: String,
    pub context_header: String,
    pub page: Option<u32>,
    pub section: Option<String>,
    pub token_estimate: u32,
}

impl Chunk {
    /// What goes into the keyword index: header + text.
    pub fn indexed_text(&self) -> String {
        format!("{}\n{}", self.context_header, self.text)
    }
}

/// Rough token estimate (≈ 4 characters per token for mixed Latin/Indic text).
pub fn estimate_tokens(s: &str) -> u32 {
    (s.chars().count() as u32).div_ceil(4)
}

pub fn context_header(title: &str, section: &Section) -> String {
    let mut parts = vec![title.to_string()];
    if let Some(h) = section.heading.as_deref().filter(|h| !h.trim().is_empty()) {
        parts.push(h.trim().to_string());
    }
    if let Some(p) = section.page {
        parts.push(format!("p.{p}"));
    }
    format!("[{}]", parts.join(" › "))
}

fn paragraphs(text: &str) -> Vec<&str> {
    let blank: Vec<&str> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if blank.len() > 1 {
        blank
    } else {
        text.lines()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect()
    }
}

/// Split at sentence ends, keeping the terminator with its sentence.
fn sentences(p: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = p.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let ends = matches!(c, '.' | '?' | '!' | '।' | '॥')
            && chars.peek().is_none_or(|(_, n)| n.is_whitespace());
        if ends {
            let end = i + c.len_utf8();
            let s = p[start..end].trim();
            if !s.is_empty() {
                out.push(s);
            }
            start = end;
        }
    }
    let rest = p[start..].trim();
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Last resort: cut a long run into max-size pieces with overlap.
fn hard_split(s: &str, max: usize, overlap: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < s.len() {
        let mut end = floor_boundary(s, (start + max).min(s.len()));
        if end <= start {
            end = s.len();
        }
        // Prefer cutting at whitespace in the last 20%.
        if end < s.len() {
            if let Some(ws) = s[start..end].rfind(char::is_whitespace) {
                if ws > max * 4 / 5 {
                    end = start + ws;
                }
            }
        }
        out.push(s[start..end].trim().to_string());
        if end >= s.len() {
            break;
        }
        let next = floor_boundary(s, end.saturating_sub(overlap));
        start = if next > start { next } else { end };
    }
    out.retain(|p| !p.is_empty());
    out
}

/// Break one section into pieces of at most `max_chars`, packing toward `target_chars`.
fn split_section(text: &str, cfg: &ChunkerConfig) -> Vec<String> {
    // 1. Units no larger than max: paragraphs, else sentences, else hard splits.
    let mut units: Vec<String> = Vec::new();
    for p in paragraphs(text) {
        if p.len() <= cfg.max_chars {
            units.push(p.to_string());
            continue;
        }
        for s in sentences(p) {
            if s.len() <= cfg.max_chars {
                units.push(s.to_string());
            } else {
                units.extend(hard_split(s, cfg.max_chars, cfg.overlap_chars));
            }
        }
    }
    // 2. Pack units greedily up to the target.
    let mut out = Vec::new();
    let mut cur = String::new();
    for u in units {
        let sep = if cur.is_empty() { 0 } else { 1 };
        if !cur.is_empty() && cur.len() + sep + u.len() > cfg.target_chars {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(&u);
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// Chunk a parsed document. `title` is usually the file name.
pub fn chunk(doc: &ParsedDoc, title: &str, cfg: &ChunkerConfig) -> Vec<Chunk> {
    let mut out = Vec::new();
    for section in &doc.sections {
        let header = context_header(title, section);
        for text in split_section(&section.text, cfg) {
            out.push(Chunk {
                ord: out.len() as u32,
                token_estimate: estimate_tokens(&text),
                text,
                context_header: header.clone(),
                page: section.page,
                section: section.heading.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairo_parse::Kind;

    fn doc(sections: Vec<Section>) -> ParsedDoc {
        ParsedDoc {
            kind: Kind::Pdf,
            sections,
            warnings: vec![],
        }
    }

    fn sec(page: Option<u32>, heading: Option<&str>, text: &str) -> Section {
        Section {
            page,
            heading: heading.map(String::from),
            text: text.to_string(),
        }
    }

    #[test]
    fn headers_and_page_boundaries() {
        let d = doc(vec![
            sec(Some(1), None, "Page one text."),
            sec(Some(2), Some("Termination"), "Notice is 60 days."),
        ]);
        let c = chunk(&d, "acme_msa.pdf", &ChunkerConfig::default());
        assert_eq!(c.len(), 2, "never merge across pages");
        assert_eq!(c[0].context_header, "[acme_msa.pdf › p.1]");
        assert_eq!(c[1].context_header, "[acme_msa.pdf › Termination › p.2]");
        assert_eq!(c[1].page, Some(2));
        assert!(
            c[1].indexed_text()
                .starts_with("[acme_msa.pdf › Termination › p.2]\nNotice")
        );
    }

    #[test]
    fn packs_paragraphs_up_to_target_and_respects_max() {
        let para = "This clause describes payment terms in detail. ".repeat(10); // ~470 chars
        let text = vec![para.trim(); 20].join("\n\n");
        let cfg = ChunkerConfig::default();
        let c = chunk(&doc(vec![sec(None, None, &text)]), "t.docx", &cfg);
        assert!(c.len() >= 3);
        for ch in &c {
            assert!(
                ch.text.len() <= cfg.max_chars,
                "chunk of {} chars",
                ch.text.len()
            );
        }
        // Paragraphs are never cut: every chunk ends at a sentence end.
        assert!(c.iter().all(|ch| ch.text.trim_end().ends_with('.')));
        let total: usize = c
            .iter()
            .map(|ch| ch.text.matches("payment terms").count())
            .sum();
        assert_eq!(total, 200, "no text lost or duplicated");
    }

    #[test]
    fn splits_long_paragraph_at_sentences_including_danda() {
        let hindi = "बैठक सोमवार को हुई। अगली डिलीवरी शुक्रवार को होगी। ".repeat(80);
        let cfg = ChunkerConfig {
            target_chars: 600,
            max_chars: 800,
            overlap_chars: 100,
        };
        let c = chunk(&doc(vec![sec(None, None, &hindi)]), "notes.md", &cfg);
        assert!(c.len() > 1);
        assert!(
            c.iter().all(|ch| ch.text.trim_end().ends_with('।')),
            "cut only at danda"
        );
    }

    #[test]
    fn hard_split_with_overlap_as_last_resort() {
        let blob = "x".repeat(10_000);
        let cfg = ChunkerConfig::default();
        let c = chunk(&doc(vec![sec(None, None, &blob)]), "blob.txt", &cfg);
        assert!(c.iter().all(|ch| ch.text.len() <= cfg.max_chars));
        let covered: usize = c.iter().map(|ch| ch.text.len()).sum();
        assert!(covered >= 10_000, "overlap means total >= original");
    }

    #[test]
    fn empty_sections_produce_no_chunks_and_ords_are_sequential() {
        let d = doc(vec![
            sec(Some(1), None, "  "),
            sec(Some(2), None, "a"),
            sec(Some(3), None, "b"),
        ]);
        let c = chunk(&d, "x.pdf", &ChunkerConfig::default());
        assert_eq!(c.iter().map(|ch| ch.ord).collect::<Vec<_>>(), vec![0, 1]);
    }

    #[test]
    fn multibyte_hard_split_never_panics() {
        let s = "गु".repeat(5000);
        let c = chunk(
            &doc(vec![sec(None, None, &s)]),
            "g.txt",
            &ChunkerConfig::default(),
        );
        assert!(!c.is_empty());
    }
}
