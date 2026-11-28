//! Instant lane (README §11.1): keyword search over chunks, grouped by document, with
//! snippets. Secret-sensitivity chunks are masked in snippets (README §14, backlog X4).

use crate::app::App;
use kairo_secrets::{Sensitivity, mask};
use std::collections::HashMap;

/// How much a file-name match adds to a document's content score.
const NAME_WEIGHT: f32 = 0.3;

#[derive(Debug, Clone)]
pub struct Result {
    pub doc_id: String,
    pub path: String,
    pub score: f32,
    pub header: String,
    pub snippet: String,
}

fn floor(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn is_term_char(c: char) -> bool {
    c.is_alphanumeric() || ('\u{0900}'..='\u{0DFF}').contains(&c)
}

/// ~240-char window containing the most distinct query terms (case-insensitive).
pub fn snippet(text: &str, query: &str) -> String {
    let lower = text.to_lowercase();
    if lower.len() != text.len() {
        // Lower-casing changed byte offsets (rare scripts): show the start.
        return window(text, 0);
    }
    let terms: Vec<String> = query
        .split(|c: char| !is_term_char(c))
        .filter(|w| w.chars().count() > 2)
        .map(str::to_lowercase)
        .collect();
    // (position, term index) of every occurrence, in text order.
    let mut hits: Vec<(usize, usize)> = Vec::new();
    for (ti, t) in terms.iter().enumerate() {
        hits.extend(lower.match_indices(t.as_str()).map(|(p, _)| (p, ti)));
    }
    hits.sort_unstable();
    let mut best = (0usize, 0usize); // (distinct terms, start)
    for (i, &(p, _)) in hits.iter().enumerate() {
        let mut seen = vec![false; terms.len()];
        let mut n = 0;
        for &(q, tj) in &hits[i..] {
            if q > p + 200 {
                break;
            }
            if !seen[tj] {
                seen[tj] = true;
                n += 1;
            }
        }
        if n > best.0 {
            best = (n, p);
        }
    }
    window(text, best.1)
}

fn window(text: &str, pos: usize) -> String {
    let pos = floor(text, pos.min(text.len()));
    let start = floor(text, pos.saturating_sub(40));
    let end = floor(text, (start + 240).min(text.len()));
    let mut s = text[start..end].replace(['\n', '\r', '\t'], " ");
    if start > 0 {
        s.insert(0, '…');
    }
    if end < text.len() {
        s.push('…');
    }
    s
}

impl App {
    pub fn search(&self, query: &str, k: usize) -> std::result::Result<Vec<Result>, String> {
        let hits = self
            .index
            .search(query, k.max(1) * 8)
            .map_err(|e| e.to_string())?;
        // Per document: best content chunk + a small boost from the file-name chunk.
        // (v0 let short file-name chunks dominate: Recall@10 79% vs 85.7% BM25 baseline.)
        #[derive(Default)]
        struct Agg {
            content: Option<(String, f32)>,
            name: Option<(String, f32)>,
        }
        let mut order: Vec<String> = Vec::new();
        let mut agg: HashMap<String, Agg> = HashMap::new();
        for h in hits {
            let e = agg.entry(h.doc_id.clone()).or_insert_with(|| {
                order.push(h.doc_id.clone());
                Agg::default()
            });
            let slot = if h.chunk_id.ends_with(":name") {
                &mut e.name
            } else {
                &mut e.content
            };
            if slot.as_ref().is_none_or(|(_, s)| h.score > *s) {
                *slot = Some((h.chunk_id, h.score));
            }
        }
        let mut best: Vec<(String, String, f32)> = order
            .into_iter()
            .filter_map(|doc| {
                let a = agg.remove(&doc)?;
                let name_score = a.name.as_ref().map_or(0.0, |n| n.1);
                match a.content {
                    Some((chunk, s)) => Some((doc, chunk, s + NAME_WEIGHT * name_score)),
                    None => a.name.map(|(chunk, s)| (doc, chunk, NAME_WEIGHT * s)),
                }
            })
            .collect();
        best.sort_by(|x, y| y.2.total_cmp(&x.2));
        best.truncate(k);
        let ids: Vec<String> = best.iter().map(|b| b.1.clone()).collect();
        let details: HashMap<String, kairo_store::ChunkDetail> = self
            .store
            .chunk_details(&ids)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|d| (d.chunk_id.clone(), d))
            .collect();
        Ok(best
            .into_iter()
            .filter_map(|(doc_id, chunk_id, score)| {
                let d = details.get(&chunk_id)?;
                let mut snip = snippet(&d.text, query);
                if d.sensitivity == "secret" {
                    snip = mask(&snip, &self.scanner.scan(&snip), Sensitivity::Secret);
                }
                Some(Result {
                    doc_id,
                    path: d.path.clone(),
                    score,
                    header: d.context_header.clone(),
                    snippet: snip,
                })
            })
            .collect())
    }

    /// Absolute path → path relative to its indexed source folder (for the eval harness).
    pub fn relative_path(&self, abs: &str) -> String {
        let roots: Vec<String> = self
            .store
            .conn()
            .prepare("SELECT path FROM sources")
            .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
            .unwrap_or_default();
        for r in roots {
            if let Some(rest) = abs.strip_prefix(&r) {
                return rest.trim_start_matches(['\\', '/']).replace('\\', "/");
            }
        }
        abs.replace('\\', "/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_centers_on_term_and_handles_unicode() {
        let t = format!(
            "{} notice period is 60 days {}",
            "a ".repeat(100),
            "b ".repeat(100)
        );
        let s = snippet(&t, "notice period");
        assert!(s.contains("notice period is 60 days"));
        // Picks the window with the most distinct terms, not the first match.
        let t2 = format!(
            "Sharma Traders intro. {} Sharma Traders notice period 60 days.",
            "filler ".repeat(60)
        );
        assert!(snippet(&t2, "notice period Sharma Traders").contains("notice period 60 days"));
        assert!(s.starts_with('…') && s.ends_with('…'));
        let h = "बैठक ".repeat(100);
        assert!(!snippet(&h, "बैठक").is_empty());
    }
}
