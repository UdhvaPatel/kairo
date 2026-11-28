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

/// Which retrievers to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Keyword,
    Vector,
    /// Keyword + vector, fused with reciprocal rank fusion.
    Hybrid,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "keyword" => Some(Mode::Keyword),
            "vector" => Some(Mode::Vector),
            "hybrid" => Some(Mode::Hybrid),
            _ => None,
        }
    }
}

/// RRF constant (Cormack et al. 2009); 60 is the standard choice and is not tuned to our eval.
const RRF_K: f32 = 60.0;

/// Keyword weight in hybrid RRF; tuned in week 6, see eval/README.md.
pub const DEFAULT_KEYWORD_WEIGHT: f32 = 1.0;

/// A per-document ranking: (doc_id, chunk to show, score), best first.
type DocRanking = Vec<(String, String, f32)>;

/// Reciprocal rank fusion of per-document rankings. The snippet chunk comes from whichever
/// ranking placed the document highest.
fn rrf(lists: &[(&DocRanking, f32)]) -> DocRanking {
    let mut fused: HashMap<String, (f32, usize, String)> = HashMap::new();
    for &(list, weight) in lists {
        for (rank, (doc, chunk, _)) in list.iter().enumerate() {
            let e = fused
                .entry(doc.clone())
                .or_insert((0.0, usize::MAX, chunk.clone()));
            e.0 += weight / (RRF_K + rank as f32 + 1.0);
            if rank < e.1 {
                e.1 = rank;
                e.2 = chunk.clone();
            }
        }
    }
    let mut out: DocRanking = fused
        .into_iter()
        .map(|(doc, (score, _, chunk))| (doc, chunk, score))
        .collect();
    // Ties (same fused score) break by doc id so results are deterministic.
    out.sort_by(|x, y| y.2.total_cmp(&x.2).then_with(|| x.0.cmp(&y.0)));
    out
}

impl App {
    /// Keyword ranking per document: best content chunk + a small boost from the file-name
    /// chunk. (v0 let short file-name chunks dominate: Recall@10 79% vs 85.7% BM25 baseline.)
    fn keyword_ranking(
        &self,
        query: &str,
        depth: usize,
    ) -> std::result::Result<DocRanking, String> {
        let hits = self.index.search(query, depth).map_err(|e| e.to_string())?;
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
        let mut best: DocRanking = order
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
        Ok(best)
    }

    /// Vector ranking per document: its most similar chunk.
    fn vector_ranking(&self, query: &str, depth: usize) -> std::result::Result<DocRanking, String> {
        let q = self
            .embedder()?
            .embed_query(query)
            .map_err(|e| e.to_string())?;
        let mut seen = std::collections::HashSet::new();
        Ok(self
            .vectors
            .search(&q, depth)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|h| seen.insert(h.doc_id.clone()))
            .map(|h| (h.doc_id, h.chunk_id, h.score))
            .collect())
    }

    /// The mode to use when the caller does not choose: hybrid once vectors exist.
    pub fn default_mode(&self) -> Mode {
        if self.vectors.is_empty() {
            Mode::Keyword
        } else {
            Mode::Hybrid
        }
    }

    #[cfg(test)]
    pub fn search(&self, query: &str, k: usize) -> std::result::Result<Vec<Result>, String> {
        self.search_mode(query, k, self.default_mode())
    }

    pub fn search_mode(
        &self,
        query: &str,
        k: usize,
        mode: Mode,
    ) -> std::result::Result<Vec<Result>, String> {
        let depth = k.max(1) * 8;
        let mut best = match mode {
            Mode::Keyword => self.keyword_ranking(query, depth)?,
            Mode::Vector => self.vector_ranking(query, depth)?,
            Mode::Hybrid => {
                let kw = self.keyword_ranking(query, depth)?;
                let vec = self.vector_ranking(query, depth)?;
                rrf(&[(&kw, self.keyword_weight), (&vec, 1.0)])
            }
        };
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

    #[test]
    fn rrf_rewards_agreement_and_keeps_best_snippet() {
        let r = |v: &[(&str, &str)]| -> DocRanking {
            v.iter()
                .map(|(d, c)| (d.to_string(), c.to_string(), 1.0))
                .collect()
        };
        let kw = r(&[("a", "a:1"), ("b", "b:1"), ("c", "c:1")]);
        let vec = r(&[("b", "b:7"), ("d", "d:1"), ("a", "a:3")]);
        let f = rrf(&[(&kw, 1.0), (&vec, 1.0)]);
        let docs: Vec<&str> = f.iter().map(|x| x.0.as_str()).collect();
        // b: ranks 2+1 → 1/62 + 1/61; a: ranks 1+3 → 1/61 + 1/63.
        assert_eq!(docs[..2], ["b", "a"], "documents in both lists win");
        assert_eq!(f[0].1, "b:7", "snippet from the list that ranked it higher");
        assert_eq!(f[1].1, "a:1");
        assert_eq!(f.len(), 4);
    }
}
