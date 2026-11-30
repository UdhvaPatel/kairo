//! Instant lane (README §11.1): keyword search over chunks, grouped by document, with
//! snippets. Secret-sensitivity chunks are masked in snippets (README §14, backlog X4).

use crate::app::App;
use kairo_secrets::{Sensitivity, mask};
use std::collections::{HashMap, HashSet};

/// How much a file-name match adds to a document's content score.
const NAME_WEIGHT: f32 = 0.3;

#[derive(Debug, Clone)]
pub struct Result {
    pub doc_id: String,
    /// The chunk shown (best match in this document); the answer lane reads its full text.
    pub chunk_id: String,
    pub path: String,
    /// Internal ranking score. Not meaningful to people (RRF scores are ~0.03); show
    /// [`Result::matched`] instead.
    pub score: f32,
    /// Why this document matched.
    pub matched: Matched,
    pub header: String,
    pub snippet: String,
    /// Near-identical copies folded into this result (e.g. the PDF export of a DOCX).
    pub duplicates: Vec<Duplicate>,
}

#[derive(Debug, Clone)]
pub struct Duplicate {
    pub doc_id: String,
    pub path: String,
}

/// Which retrievers found the document. Honest and explainable, unlike a raw score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matched {
    /// Found by both: shares your words and your meaning.
    WordsAndMeaning,
    /// Found only by keyword search.
    Words,
    /// Found only by meaning (different words or another language).
    Meaning,
    /// Neither signal is strong: probably filler after the real matches.
    Weak,
}

impl Matched {
    pub fn label(self) -> &'static str {
        match self {
            Matched::WordsAndMeaning => "matches words + meaning",
            Matched::Words => "matches words",
            Matched::Meaning => "similar meaning",
            Matched::Weak => "weak match",
        }
    }
}

/// A keyword hit is "strong" when its BM25 score is at least this share of the best one.
/// Labels only: these thresholds never change the ranking.
const KEYWORD_STRONG_RATIO: f32 = 0.6;
/// A vector hit is "strong" within this cosine distance of the best one. e5 scores are
/// compressed (relevant ≈ 0.82–0.87, unrelated ≈ 0.76–0.80), so the gap is small.
const VECTOR_STRONG_GAP: f32 = 0.04;

fn strong_matches(
    ranking: &DocRanking,
    k: usize,
    strong: impl Fn(f32, f32) -> bool,
) -> HashSet<String> {
    let Some(top) = ranking.first().map(|x| x.2) else {
        return HashSet::new();
    };
    ranking
        .iter()
        .take(k)
        .filter(|x| strong(top, x.2))
        .map(|x| x.0.clone())
        .collect()
}

/// Which copy of a folded duplicate to show: editable originals before PDF exports.
fn format_preference(path: &str) -> u8 {
    let ext = std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "docx" | "pptx" | "xlsx" | "md" | "txt" | "csv" => 0,
        "pdf" => 1,
        _ => 2,
    }
}

/// Word 3-shingles (lower-cased) for near-duplicate detection.
pub(crate) fn shingles(text: &str) -> HashSet<u64> {
    use std::hash::{Hash, Hasher};
    let words: Vec<String> = text
        .split(|c: char| !is_term_char(c))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    words
        .windows(3)
        .map(|w| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            w.hash(&mut h);
            h.finish()
        })
        .collect()
}

fn jaccard(a: &HashSet<u64>, b: &HashSet<u64>) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f32;
    inter / ((a.len() + b.len()) as f32 - inter)
}

/// File name without extension, plus its folder, lower-cased: `c:\x\letter` for
/// `C:\x\Letter.docx` and `C:\x\letter.pdf`.
fn stem_key(path: &str) -> String {
    let p = std::path::Path::new(path);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let dir = p.parent().map(|d| d.to_string_lossy()).unwrap_or_default();
    format!("{dir}\\{stem}").to_lowercase()
}

/// Same document saved in two formats (same folder + name, mostly the same text), or two
/// files whose text is almost identical. Different versions of a contract usually differ
/// in more than 5% of their phrases, so they are kept apart (temporal questions need both).
fn near_duplicate(a_path: &str, a: &HashSet<u64>, b_path: &str, b: &HashSet<u64>) -> bool {
    let sim = jaccard(a, b);
    (stem_key(a_path) == stem_key(b_path) && sim >= 0.5) || sim >= 0.95
}

fn floor(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub(crate) fn is_term_char(c: char) -> bool {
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

/// Results reranked by `--rerank` (SP-9: 10 chunks ≈ 0.3–0.9 s on a 4-thread CPU).
pub const RERANK_TOP: usize = 10;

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

    /// Reorder the top `rerank_top` documents by cross-encoder score of their shown chunk.
    fn rerank(&self, query: &str, best: &mut DocRanking) -> std::result::Result<(), String> {
        let n = self.rerank_top.min(best.len());
        if n < 2 {
            return Ok(());
        }
        let ids: Vec<String> = best[..n].iter().map(|b| b.1.clone()).collect();
        let details: HashMap<String, kairo_store::ChunkDetail> = self
            .store
            .chunk_details(&ids)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|d| (d.chunk_id.clone(), d))
            .collect();
        let texts: Vec<String> = ids
            .iter()
            .map(|id| {
                details.get(id).map_or_else(String::new, |d| {
                    let body = if d.sensitivity == "secret" {
                        mask(&d.text, &self.scanner.scan(&d.text), Sensitivity::Secret)
                    } else {
                        d.text.clone()
                    };
                    format!("{}\n{body}", d.context_header)
                })
            })
            .collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let scores = self
            .reranker()?
            .score(query, &refs)
            .map_err(|e| e.to_string())?;
        let mut head: Vec<((String, String, f32), f32)> = best.drain(..n).zip(scores).collect();
        head.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (i, (item, _)) in head.into_iter().enumerate() {
            best.insert(i, item);
        }
        Ok(())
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
        self.check_query_language(query)?;
        let depth = k.max(1) * 8;
        let kw = match mode {
            Mode::Keyword | Mode::Hybrid => self.keyword_ranking(query, depth)?,
            Mode::Vector => Vec::new(),
        };
        let vec = match mode {
            Mode::Vector | Mode::Hybrid => self.vector_ranking(query, depth)?,
            Mode::Keyword => Vec::new(),
        };
        // Labels count only *strong* matches. Membership alone means nothing: in a small
        // folder almost every file shares a common word with the question, and the vector
        // list ranks every file. Strong = within the top k and close to the best score.
        // The cutoff is 2k because duplicate copies (DOCX + PDF) each take a rank.
        let kw_docs = strong_matches(&kw, k * 2, |top, s| s >= top * KEYWORD_STRONG_RATIO);
        let vec_docs = strong_matches(&vec, k * 2, |top, s| s >= top - VECTOR_STRONG_GAP);
        let mut best = match mode {
            Mode::Keyword => kw,
            Mode::Vector => vec,
            Mode::Hybrid => rrf(&[(&kw, self.keyword_weight), (&vec, 1.0)]),
        };
        // Reranking in search: developer CLI only (`--rerank`); the app never sets
        // rerank_top (instant search runs on every keystroke). Skipped without the engine.
        if self.rerank_top > 0 && self.reranker().is_ok() {
            self.rerank(query, &mut best)?;
        }
        // Over-fetch a little so folding duplicates still leaves k results.
        best.truncate(k * 2);
        let ids: Vec<String> = best.iter().map(|b| b.1.clone()).collect();
        let details: HashMap<String, kairo_store::ChunkDetail> = self
            .store
            .chunk_details(&ids)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|d| (d.chunk_id.clone(), d))
            .collect();
        let mut out: Vec<(Result, HashSet<u64>)> = Vec::new();
        for (doc_id, chunk_id, score) in best {
            let Some(d) = details.get(&chunk_id) else {
                continue;
            };
            if self.hidden_by_plan(&d.text) {
                continue;
            }
            let sh = shingles(&d.text);
            if let Some((primary, _)) = out
                .iter_mut()
                .find(|(r, psh)| near_duplicate(&r.path, psh, &d.path, &sh))
            {
                if format_preference(&d.path) < format_preference(&primary.path) {
                    // Show the editable original (e.g. DOCX) in the primary's rank position,
                    // whichever copy happened to rank higher.
                    let old = Duplicate {
                        doc_id: std::mem::replace(&mut primary.doc_id, doc_id),
                        path: std::mem::replace(&mut primary.path, d.path.clone()),
                    };
                    primary.chunk_id = chunk_id.clone();
                    primary.header = d.context_header.clone();
                    primary.snippet = self.safe_snippet(d, query);
                    primary.duplicates.insert(0, old);
                } else {
                    primary.duplicates.push(Duplicate {
                        doc_id,
                        path: d.path.clone(),
                    });
                }
                continue;
            }
            if out.len() == k {
                continue; // still scanning, only to fold duplicates of shown results
            }
            let snip = self.safe_snippet(d, query);
            out.push((
                Result {
                    doc_id,
                    chunk_id: chunk_id.clone(),
                    path: d.path.clone(),
                    score,
                    matched: Matched::Weak, // set below, once duplicates are folded
                    header: d.context_header.clone(),
                    snippet: snip,
                    duplicates: Vec::new(),
                },
                sh,
            ));
        }
        // Label each folded group by its strongest copy: the copies have the same text, but
        // only one of them may have ranked high enough in each list.
        Ok(out
            .into_iter()
            .map(|(mut r, _)| {
                let ids: Vec<&str> = std::iter::once(r.doc_id.as_str())
                    .chain(r.duplicates.iter().map(|d| d.doc_id.as_str()))
                    .collect();
                let words = ids.iter().any(|id| kw_docs.contains(*id));
                let meaning = ids.iter().any(|id| vec_docs.contains(*id));
                r.matched = match (words, meaning) {
                    (true, true) => Matched::WordsAndMeaning,
                    (true, false) => Matched::Words,
                    (false, true) => Matched::Meaning,
                    (false, false) => Matched::Weak,
                };
                r
            })
            .collect())
    }

    /// Snippet with secrets masked for secret-sensitivity chunks.
    fn safe_snippet(&self, d: &kairo_store::ChunkDetail, query: &str) -> String {
        let snip = snippet(&d.text, query);
        if d.sensitivity == "secret" {
            mask(&snip, &self.scanner.scan(&snip), Sensitivity::Secret)
        } else {
            snip
        }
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
    fn near_duplicates_fold_but_versions_stay_apart() {
        let letter = "Dear Hiring Committee, I am excited to apply for the Museum Visitor \
            Services position at the Crow Museum. As a graduate student who has spent the \
            past year welcoming new students and supporting cross-cultural programming.";
        let pdf_text = letter.replace("supporting", "supported");
        let (a, b) = (shingles(letter), shingles(&pdf_text));
        assert!(near_duplicate(
            r"C:\d\CM_Letter.docx",
            &a,
            r"C:\d\cm_letter.pdf",
            &b
        ));
        // Same text, different name: only folded when almost identical.
        assert!(!near_duplicate(r"C:\d\one.docx", &a, r"C:\d\two.docx", &b));
        assert!(near_duplicate(r"C:\d\one.docx", &a, r"C:\d\copy.docx", &a));
        // Another letter from the same template is not a duplicate.
        let other = "Dear Hiring Team, I am applying for the Office Assistant position \
            with the Basic Needs Resource Center. As a graduate student who has worked \
            directly with the campus community in housing.";
        assert!(!near_duplicate(
            r"C:\d\CM_Letter.docx",
            &a,
            r"C:\d\CM_Letter.pdf",
            &shingles(other)
        ));
    }

    #[test]
    fn strong_matches_and_format_preference() {
        let r = |v: &[(&str, f32)]| -> DocRanking {
            v.iter()
                .map(|(d, s)| (d.to_string(), format!("{d}:1"), *s))
                .collect()
        };
        let kw = r(&[("a", 10.0), ("b", 6.0), ("c", 2.0)]);
        let strong = strong_matches(&kw, 10, |top, s| s >= top * KEYWORD_STRONG_RATIO);
        assert!(strong.contains("a") && strong.contains("b") && !strong.contains("c"));
        let vec = r(&[("a", 0.86), ("b", 0.83), ("c", 0.79)]);
        let strong = strong_matches(&vec, 10, |top, s| s >= top - VECTOR_STRONG_GAP);
        assert!(strong.contains("b") && !strong.contains("c"));
        assert!(
            strong_matches(&vec, 1, |_, _| true).len() == 1,
            "only the top k"
        );
        assert!(strong_matches(&Vec::new(), 5, |_, _| true).is_empty());
        assert!(format_preference(r"C:\x\Letter.DOCX") < format_preference(r"C:\x\Letter.pdf"));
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
