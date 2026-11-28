//! Kairo core (Phase 1, in progress).
//!
//!   kairo-core --version
//!   kairo-core scan <folder>                          discovery report (counts only)
//!   kairo-core index <folder> [--data DIR] [--workers N]
//!   kairo-core search "<query>" [--data DIR] [--k N]
//!   kairo-core search --json [--data DIR]             eval-harness mode: stdin {"query","k"} → stdout JSON
//!   kairo-core stats [--data DIR]

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod app;
mod pipeline;
mod search;

use app::{App, default_data_dir};
use kairo_ingest::filters::Filters;
use kairo_ingest::walk::{default_threads, usable_cpus, walk};
use kairo_ingest::{Decision, Reason};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

fn version() -> String {
    format!("kairo-core {}", env!("CARGO_PKG_VERSION"))
}

struct Args {
    positional: Vec<String>,
    data: PathBuf,
    k: usize,
    workers: usize,
    json: bool,
}

fn parse_args(raw: &[String]) -> Result<Args, String> {
    let mut a = Args {
        positional: vec![],
        data: default_data_dir(),
        k: 10,
        workers: usable_cpus().min(4),
        json: false,
    };
    let mut it = raw.iter();
    while let Some(x) = it.next() {
        let mut val = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match x.as_str() {
            "--data" => a.data = PathBuf::from(val("--data")?),
            "--k" => a.k = val("--k")?.parse().map_err(|_| "--k must be a number")?,
            "--workers" => {
                a.workers = val("--workers")?
                    .parse()
                    .map_err(|_| "--workers must be a number")?
            }
            "--json" => a.json = true,
            _ => a.positional.push(x.clone()),
        }
    }
    Ok(a)
}

fn scan(folder: &str) -> Result<(), String> {
    let filters = Filters::builtin().map_err(|e| e.to_string())?;
    let t = Instant::now();
    let rep = walk(std::path::Path::new(folder), &filters, default_threads());
    let secs = t.elapsed().as_secs_f64();
    let index = rep.count(|d| *d == Decision::Index);
    let mut name_only: BTreeMap<Reason, usize> = BTreeMap::new();
    for f in &rep.files {
        if let Decision::NameOnly(r) = f.decision {
            *name_only.entry(r).or_default() += 1;
        }
    }
    println!(
        "Scanned {} folders in {secs:.2} s ({} threads, {} usable CPUs)",
        rep.dirs_scanned,
        default_threads(),
        usable_cpus()
    );
    println!("  files to index:              {index}");
    println!(
        "  searchable by name only:     {}",
        name_only.values().sum::<usize>()
    );
    for (r, n) in &name_only {
        println!("    {n:>8}  {}", r.describe());
    }
    println!("  skipped:");
    for (r, n) in &rep.skipped {
        println!("    {n:>8}  {}", r.describe());
    }
    Ok(())
}

fn index(a: &Args) -> Result<(), String> {
    let folder = a
        .positional
        .get(1)
        .ok_or("usage: kairo-core index <folder>")?;
    let mut app = App::open(&a.data)?;
    let rep = app.index_folder(std::path::Path::new(folder), a.workers)?;
    let (docs, chunks) = app.store.counts().map_err(|e| e.to_string())?;
    println!(
        "Indexed in {:.2} s with {} sandboxed worker(s)",
        rep.secs, rep.worker_spawns
    );
    println!("  files seen:        {}", rep.files_seen);
    println!("  parsed:            {}", rep.parsed);
    println!("  unchanged:         {}", rep.unchanged);
    println!("  name only:         {}", rep.name_only);
    println!("  removed (deleted): {}", rep.deleted);
    println!("  rejected/failed:   {}", rep.rejected.len());
    for (rel, why) in rep.rejected.iter().take(10) {
        println!("      {rel}: {why}");
    }
    println!(
        "  chunks written:    {} ({} flagged secret)",
        rep.chunks_written, rep.secret_chunks
    );
    println!("  store totals:      {docs} documents, {chunks} chunks");
    Ok(())
}

fn search(a: &Args) -> Result<(), String> {
    let app = App::open(&a.data)?;
    if a.json {
        let mut input = String::new();
        std::io::stdin()
            .read_to_string(&mut input)
            .map_err(|e| e.to_string())?;
        let v: serde_json::Value = serde_json::from_str(&input).map_err(|e| e.to_string())?;
        let q = v["query"].as_str().ok_or("missing query")?;
        let k = v["k"].as_u64().unwrap_or(a.k as u64) as usize;
        let out: Vec<serde_json::Value> = app
            .search(q, k)?
            .into_iter()
            .map(|r| serde_json::json!({ "doc_id": app.relative_path(&r.path), "kairo_id": r.doc_id, "score": r.score }))
            .collect();
        println!("{}", serde_json::Value::Array(out));
        return Ok(());
    }
    let q = a.positional[1..].join(" ");
    if q.trim().is_empty() {
        return Err("usage: kairo-core search \"<query>\"".into());
    }
    let t = Instant::now();
    let results = app.search(&q, a.k)?;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    println!("{} result(s) in {ms:.1} ms\n", results.len());
    for (i, r) in results.iter().enumerate() {
        println!("{:>2}. {}  (score {:.2})", i + 1, r.path, r.score);
        println!("    {}", r.header);
        println!("    {}\n", r.snippet);
    }
    Ok(())
}

fn stats(a: &Args) -> Result<(), String> {
    let app = App::open(&a.data)?;
    let (docs, chunks) = app.store.counts().map_err(|e| e.to_string())?;
    println!("data folder:   {}", app.data_dir.display());
    println!("documents:     {docs}");
    println!("chunks:        {chunks}");
    println!(
        "index entries: {} (+{} deleted, pending purge)",
        app.index.num_chunks(),
        app.index.deleted_docs().unwrap_or(0)
    );
    println!(
        "encryption:    keyword index yes · database {}",
        if kairo_store::encryption_available() {
            "yes (SQLCipher)"
        } else {
            "NO (debug build without sqlcipher)"
        }
    );
    Ok(())
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse_args(&raw) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let result = match args.positional.first().map(String::as_str) {
        None | Some("--version") => {
            println!("{}", version());
            Ok(())
        }
        Some("scan") => match args.positional.get(1) {
            Some(f) => scan(f),
            None => Err("usage: kairo-core scan <folder>".into()),
        },
        Some("index") => index(&args),
        Some("search") => search(&args),
        Some("stats") => stats(&args),
        Some(other) => Err(format!("unknown command: {other}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_starts_with_name() {
        assert!(version().starts_with("kairo-core "));
    }

    #[test]
    fn args_parse() {
        let a = parse_args(&[
            "search".into(),
            "notice".into(),
            "--k".into(),
            "3".into(),
            "--json".into(),
        ])
        .unwrap();
        assert_eq!(a.positional, vec!["search", "notice"]);
        assert_eq!(a.k, 3);
        assert!(a.json);
    }
}
