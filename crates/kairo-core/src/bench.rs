//! `kairo-core bench`: in-process performance check against README §19 (Phase 1 exit).
//!
//! Opens the data folder once, warms the models, then measures:
//! - **keystroke → instant results:** every prefix (≥ 3 characters) of every query, searched
//!   the way the desktop app does (default mode, k = 10), as if typed;
//! - **answer-lane retrieval:** `prepare_answer` (hybrid + rerank + source selection), no
//!   generation;
//! - **query embedding** latency;
//! - **memory** (working set) with the models loaded, and **index size** vs extracted text.
//!
//! Prints a summary, or one JSON object with `--json` (for `eval/harness/run_exit.py`).
//! Query text never leaves the process; the output has numbers only.

use kairo_core::answer::{Backend, Prepared};
use kairo_core::app::App;
use std::path::Path;
use std::time::Instant;

pub struct Latency {
    pub n: usize,
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
}

impl Latency {
    fn from(mut ms: Vec<f64>) -> Self {
        ms.sort_by(f64::total_cmp);
        let pick = |q: f64| {
            if ms.is_empty() {
                0.0
            } else {
                ms[((ms.len() as f64 * q).ceil() as usize).clamp(1, ms.len()) - 1]
            }
        };
        Self {
            n: ms.len(),
            p50: pick(0.50),
            p95: pick(0.95),
            max: ms.last().copied().unwrap_or(0.0),
        }
    }

    fn json(&self) -> serde_json::Value {
        serde_json::json!({ "n": self.n, "p50_ms": self.p50, "p95_ms": self.p95, "max_ms": self.max })
    }
}

/// Prefixes as typed: every char boundary from the third character on, trailing spaces skipped.
pub fn typed_prefixes(q: &str) -> Vec<&str> {
    let q = q.trim();
    let mut out = Vec::new();
    for (i, (pos, ch)) in q.char_indices().enumerate() {
        let end = pos + ch.len_utf8();
        if i >= 2 && !ch.is_whitespace() {
            out.push(&q[..end]);
        }
    }
    out
}

fn dir_bytes(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_bytes(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

/// Working set of this process in bytes, from `tasklist` (no unsafe code in kairo-core).
fn working_set() -> Option<u64> {
    let pid = std::process::id();
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .output()
        .ok()?;
    let line = String::from_utf8_lossy(&out.stdout);
    // "kairo-core.exe","1234","Console","1","123,456 K" (separator depends on locale)
    let field = line.trim().rsplit("\",\"").next()?;
    let kb: String = field.chars().filter(char::is_ascii_digit).collect();
    kb.parse::<u64>().ok().map(|k| k * 1024)
}

pub fn run(app: &mut App, queries: &[String], json: bool) -> Result<(), String> {
    if queries.is_empty() {
        return Err("no queries".into());
    }
    let (docs, chunks) = app.store.counts().map_err(|e| e.to_string())?;
    let mem_open = working_set();

    // Warm up: load models and touch the index (the app does this at startup).
    let t = Instant::now();
    let has_vectors = !app.vectors.is_empty();
    if has_vectors {
        app.embedder()?
            .embed_query("warm up")
            .map_err(|e| e.to_string())?;
    }
    let mem_embedder = working_set();
    let reranker_ok = app.reranker().is_ok();
    let mode = app.default_mode();
    app.search_mode(&queries[0], 10, mode)?;
    let warm_secs = t.elapsed().as_secs_f64();
    let mem_warm = working_set();

    let mut keystroke = Vec::new();
    for q in queries {
        for p in typed_prefixes(q) {
            let t = Instant::now();
            app.search_mode(p, 10, mode)?;
            keystroke.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let mut keyword = Vec::new();
    let mut retrieval = Vec::new();
    let mut embed = Vec::new();
    for q in queries {
        let t = Instant::now();
        app.search_mode(q, 10, kairo_core::search::Mode::Keyword)?;
        keyword.push(t.elapsed().as_secs_f64() * 1000.0);
        if has_vectors {
            let t = Instant::now();
            app.embedder()?.embed_query(q).map_err(|e| e.to_string())?;
            embed.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let t = Instant::now();
        match app.prepare_answer(q, Backend::Local)? {
            Prepared::Done(_) | Prepared::Generate(_) => {}
        }
        retrieval.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let mem_after = working_set();

    let index_bytes =
        dir_bytes(&app.data_dir.join("keyword-index")) + dir_bytes(&app.data_dir.join("vectors"));
    let db_bytes =
        dir_bytes(&app.data_dir.join("kairo.db")) + dir_bytes(&app.data_dir.join("kairo.db-wal"));
    let text_bytes = app.store.text_bytes().map_err(|e| e.to_string())?;

    let keystroke = Latency::from(keystroke);
    let keyword = Latency::from(keyword);
    let retrieval = Latency::from(retrieval);
    let embed = Latency::from(embed);
    let ratio = index_bytes as f64 / text_bytes.max(1) as f64;
    let mb = |b: Option<u64>| b.map(|b| b as f64 / 1_048_576.0);

    if json {
        let v = serde_json::json!({
            "documents": docs,
            "chunks": chunks,
            "vectors": app.vectors.len(),
            "mode": format!("{mode:?}"),
            "reranker": reranker_ok,
            "warm_up_s": warm_secs,
            "keystroke": keystroke.json(),
            "keyword_full_query": keyword.json(),
            "query_embedding": embed.json(),
            "answer_retrieval": retrieval.json(),
            "memory_mb": { "opened": mb(mem_open), "embedder_loaded": mb(mem_embedder), "models_loaded": mb(mem_warm), "after": mb(mem_after) },
            "text_bytes": text_bytes,
            "index_bytes": index_bytes,
            "db_bytes": db_bytes,
            "index_to_text": ratio,
        });
        println!("{v}");
        return Ok(());
    }
    println!(
        "{docs} documents, {chunks} chunks, {} vectors · instant mode {mode:?} · reranker {}",
        app.vectors.len(),
        if reranker_ok { "on" } else { "off" }
    );
    println!("warm-up (models + first search): {warm_secs:.2} s");
    let row = |name: &str, l: &Latency| {
        println!(
            "  {name:<34} n={:<5} p50 {:>7.1} ms  p95 {:>7.1} ms  max {:>7.1} ms",
            l.n, l.p50, l.p95, l.max
        )
    };
    row("keystroke → instant results", &keystroke);
    row("keyword only (full query)", &keyword);
    if has_vectors {
        row("query embedding", &embed);
    }
    row("answer-lane retrieval", &retrieval);
    let show = |b: Option<f64>| b.map_or("?".into(), |v| format!("{v:.0} MB"));
    println!(
        "memory (working set): opened {} · embedder {} · + reranker {} · after {}",
        show(mb(mem_open)),
        show(mb(mem_embedder)),
        show(mb(mem_warm)),
        show(mb(mem_after))
    );
    println!(
        "index size: {:.1} MB keyword+vectors for {:.1} MB of text ({:.0}%); database {:.1} MB",
        index_bytes as f64 / 1_048_576.0,
        text_bytes as f64 / 1_048_576.0,
        ratio * 100.0,
        db_bytes as f64 / 1_048_576.0
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_as_typed() {
        assert_eq!(typed_prefixes("ab"), Vec::<&str>::new());
        assert_eq!(typed_prefixes("abc d"), vec!["abc", "abc d"]);
        assert_eq!(typed_prefixes("नमस्ते").len(), 4);
    }

    #[test]
    fn percentiles() {
        let l = Latency::from((1..=100).map(f64::from).collect());
        assert_eq!((l.p50, l.p95, l.max), (50.0, 95.0, 100.0));
        assert_eq!(Latency::from(vec![]).p95, 0.0);
    }
}
