//! Built-in document viewer (README §22 week 9): a document's text in reading order, with
//! the cited or matched passage marked and the question's words highlighted inside it.
//!
//! Built here, not in the UI, so that:
//! - the UI only places **text nodes** (it never receives HTML for a document);
//! - secrets stay masked exactly as in snippets and prompts;
//! - the webview never names a file: it passes a chunk id it got from the core, and the core
//!   resolves it (an id the store doesn't know is an error).

use crate::app::App;
use crate::search::is_term_char;
use kairo_secrets::{Sensitivity, mask};

/// The viewer stops after this much text (very large documents) and says so.
const MAX_VIEW_CHARS: usize = 2_000_000;

/// Words too common to highlight.
const STOPWORDS: &[&str] = &[
    "the", "and", "for", "what", "who", "whom", "did", "was", "were", "with", "from", "that",
    "this", "are", "how", "when", "where", "which", "does", "have", "has", "had", "about", "into",
    "your", "you", "our", "their", "they", "can", "will", "there", "been", "any", "all", "not",
    "but", "its", "his", "her", "per", "out", "why", "may", "should", "would", "could",
];

/// A run of text, highlighted or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub mark: bool,
}

#[derive(Debug, Clone)]
pub struct Passage {
    pub chunk_id: String,
    pub page: Option<u32>,
    /// Section path from the chunker (e.g. "Contract › Termination").
    pub header: String,
    pub spans: Vec<Span>,
    /// The passage that was cited or matched: the viewer scrolls to it and outlines it.
    pub target: bool,
}

#[derive(Debug, Clone)]
pub struct DocView {
    pub doc_id: String,
    pub path: String,
    pub title: String,
    /// indexed | name_only | error
    pub status: String,
    pub skip_reason: Option<String>,
    /// Last modified, YYYY-MM-DD.
    pub modified: String,
    pub passages: Vec<Passage>,
    /// Passages in which secrets were masked.
    pub masked: usize,
    /// The document was longer than the viewer shows.
    pub truncated: bool,
}

/// Lower-cased words worth highlighting from a query: three or more characters (two for
/// numbers), no stopwords, no repeats.
pub fn query_terms(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in query.split(|c: char| !is_term_char(c)) {
        let w = w.to_lowercase();
        let n = w.chars().count();
        let numeric = w.chars().all(|c| c.is_ascii_digit());
        if (n >= 3 || (numeric && n >= 2)) && !STOPWORDS.contains(&w.as_str()) && !out.contains(&w)
        {
            out.push(w);
        }
    }
    out
}

/// Does a word of the document match a query term? Exact, or a prefix for terms of four or
/// more letters ("contract" marks "contracts"), compared case-insensitively.
fn word_matches(word: &str, terms: &[String]) -> bool {
    let w = word.to_lowercase();
    terms
        .iter()
        .any(|t| w == *t || (t.chars().count() >= 4 && w.starts_with(t.as_str())))
}

/// Split `text` into spans, marking whole words that match `terms`.
pub fn highlight(text: &str, terms: &[String]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut push = |s: &str, mark: bool| {
        if s.is_empty() {
            return;
        }
        match spans.last_mut() {
            Some(last) if last.mark == mark => last.text.push_str(s),
            _ => spans.push(Span {
                text: s.to_string(),
                mark,
            }),
        }
    };
    if terms.is_empty() {
        push(text, false);
        return spans;
    }
    let mut word_start: Option<usize> = None;
    let mut plain_start = 0usize;
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        let in_word = i < text.len() && is_term_char(c);
        match (word_start, in_word) {
            (None, true) => word_start = Some(i),
            (Some(ws), false) => {
                if word_matches(&text[ws..i], terms) {
                    push(&text[plain_start..ws], false);
                    push(&text[ws..i], true);
                    plain_start = i;
                }
                word_start = None;
            }
            _ => {}
        }
    }
    push(&text[plain_start..], false);
    spans
}

impl App {
    /// The document containing `chunk_id`, with that passage as the target.
    pub fn view_chunk(&self, chunk_id: &str, query: &str) -> Result<DocView, String> {
        let detail = self
            .store
            .chunk_details(&[chunk_id.to_string()])
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .ok_or("this passage is no longer in the index (the file changed or was removed)")?;
        self.view_document(&detail.doc_id, Some(chunk_id), query)
    }

    /// A whole document. `focus` marks one passage; when it is the file-name entry (or
    /// missing), the first passage containing a query word becomes the target.
    pub fn view_document(
        &self,
        doc_id: &str,
        focus: Option<&str>,
        query: &str,
    ) -> Result<DocView, String> {
        let info = self
            .store
            .document_info(doc_id)
            .map_err(|e| e.to_string())?
            .ok_or("this document is no longer in the index")?;
        let chunks = self
            .store
            .document_chunks(doc_id)
            .map_err(|e| e.to_string())?;
        let terms = query_terms(query);
        let mut view = DocView {
            doc_id: info.id,
            path: info.path,
            title: info.title,
            status: info.status,
            skip_reason: info.skip_reason,
            modified: crate::answer::date_from_ms(info.mtime_ms),
            passages: Vec::new(),
            masked: 0,
            truncated: false,
        };
        let mut used = 0usize;
        for c in chunks {
            if used + c.text.len() > MAX_VIEW_CHARS {
                view.truncated = true;
                break;
            }
            used += c.text.len();
            let text = if c.sensitivity == "secret" {
                view.masked += 1;
                mask(&c.text, &self.scanner.scan(&c.text), Sensitivity::Secret)
            } else {
                c.text
            };
            let target = focus == Some(c.chunk_id.as_str());
            view.passages.push(Passage {
                spans: highlight(&text, &terms),
                chunk_id: c.chunk_id,
                page: c.page,
                header: c.context_header,
                target,
            });
        }
        if !view.passages.iter().any(|p| p.target) {
            if let Some(p) = view
                .passages
                .iter_mut()
                .find(|p| p.spans.iter().any(|s| s.mark))
            {
                p.target = true;
            }
        }
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(spans: &[Span]) -> Vec<&str> {
        spans
            .iter()
            .filter(|s| s.mark)
            .map(|s| s.text.as_str())
            .collect()
    }

    #[test]
    fn terms_drop_stopwords_short_words_and_repeats() {
        assert_eq!(
            query_terms("What is the notice period in the Acme contract? notice"),
            ["notice", "period", "acme", "contract"]
        );
        assert_eq!(query_terms("budget 2027 in Q3"), ["budget", "2027"]);
        assert_eq!(query_terms("अनुबंध कब तक"), ["अनुबंध"]);
    }

    #[test]
    fn highlight_marks_whole_words_case_insensitively() {
        let t = query_terms("contract notice");
        let s = highlight(
            "The Contracts say: NOTICE is 30 days; noticeable recontract.",
            &t,
        );
        assert_eq!(marked(&s), ["Contracts", "NOTICE", "noticeable"]);
        // Every byte is kept, in order.
        let joined: String = s.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(
            joined,
            "The Contracts say: NOTICE is 30 days; noticeable recontract."
        );
    }

    #[test]
    fn short_terms_match_exactly_only() {
        let t = query_terms("tax");
        assert_eq!(marked(&highlight("tax taxes Tax.", &t)), ["tax", "Tax"]);
    }

    #[test]
    fn highlight_handles_devanagari_and_no_terms() {
        let t = query_terms("अनुबंध");
        let s = highlight("श्रीराम ट्रांसपोर्ट के साथ अनुबंध 31 मार्च", &t);
        assert_eq!(marked(&s), ["अनुबंध"]);
        assert_eq!(
            highlight("plain text", &[]),
            [Span {
                text: "plain text".into(),
                mark: false
            }]
        );
        assert!(highlight("", &t).is_empty());
    }

    #[test]
    fn markup_in_documents_stays_text() {
        // The viewer never builds HTML; spans carry raw text for text nodes.
        let s = highlight(
            "<img src=x onerror=alert(1)> contract",
            &query_terms("contract"),
        );
        assert_eq!(s[0].text, "<img src=x onerror=alert(1)> ");
        assert!(s[1].mark);
    }
}
