//! Kairo core (Phase 1, in progress).
//!
//!   kairo-core --version
//!   kairo-core scan <folder>                          discovery report (counts only)
//!   kairo-core index <folder> [--data DIR] [--workers N] [--no-embed]
//!   kairo-core embed [--data DIR]                     embed chunks that have no vector yet
//!   kairo-core search "<query>" [--data DIR] [--k N] [--mode keyword|vector|hybrid] [--rerank]
//!   kairo-core search --json "<query>" [--data DIR] [--k N]  structured search evidence as JSON
//!   kairo-core search --json [--data DIR]             eval mode: stdin {"query","k"} → stdout JSON
//!   kairo-core ask "<question>" [--cloud] [--html FILE] [--data DIR]   checked, cited answer
//!   kairo-core key set|remove <provider>              store / delete a cloud AI key (DPAPI): nvidia, anthropic, openai, …
//!   kairo-core ledger [--data DIR]                    what left this machine, when and why
//!   kairo-core stats [--data DIR]
//!   kairo-core offline on|off|status [--data DIR]    Offline mode: no network at all
//!   kairo-core models [download <name>]               installed models; download (hash-checked)
//!   kairo-core system [--data DIR]                    hardware tier and disk encryption
//!   kairo-core update verify <file> <sig> <pubkey>    release QA: check a Tauri update signature
//!   kairo-core bench <queries.txt> [--json] [--data DIR]   search speed, memory, index size (§19)
//!   kairo-core license status|activate <key>|remove [--data DIR]   licence key (ADR-0019)

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod bench;

use kairo_core::app::{App, default_data_dir};
use kairo_core::{answer, render, search, verify};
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
    embed: bool,
    mode: Option<search::Mode>,
    kw_weight: Option<f32>,
    rerank: bool,
    cloud: bool,
    html: Option<String>,
}

fn parse_args(raw: &[String]) -> Result<Args, String> {
    let mut a = Args {
        positional: vec![],
        data: default_data_dir(),
        k: 10,
        workers: usable_cpus().min(4),
        json: false,
        embed: true,
        mode: None,
        kw_weight: None,
        rerank: false,
        cloud: false,
        html: None,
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
            "--no-embed" => a.embed = false,
            "--rerank" => a.rerank = true,
            "--cloud" => a.cloud = true,
            "--html" => a.html = Some(val("--html")?),
            // Tuning knob for evaluation (hybrid keyword weight; vector weight is 1.0).
            "--kw-weight" => {
                a.kw_weight = Some(
                    val("--kw-weight")?
                        .parse()
                        .map_err(|_| "--kw-weight must be a number")?,
                )
            }
            "--mode" => {
                let m = val("--mode")?;
                a.mode = Some(
                    search::Mode::parse(&m).ok_or("--mode must be keyword, vector or hybrid")?,
                );
            }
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
    if a.embed {
        embed_report(&mut app);
    }
    Ok(())
}

/// Deep lane. A missing model is a warning, not an error: keyword search still works.
fn embed_report(app: &mut App) {
    match app.embed_pending(true) {
        Ok(r) if r.embedded == 0 => {
            println!("  vectors:           up to date ({})", app.vectors.len())
        }
        Ok(r) => println!(
            "  vectors:           {} chunks embedded in {:.1} s ({:.1}/s), {} total",
            r.embedded,
            r.secs,
            r.embedded as f64 / r.secs.max(1e-9),
            app.vectors.len()
        ),
        Err(e) => eprintln!(
            "  warning: meaning-based search unavailable ({e}); keyword search still works"
        ),
    }
}

fn embed(a: &Args) -> Result<(), String> {
    let mut app = App::open(&a.data)?;
    embed_report(&mut app);
    Ok(())
}

fn search(a: &Args) -> Result<(), String> {
    let mut app = App::open(&a.data)?;
    if a.rerank {
        app.rerank_top = search::RERANK_TOP;
    }
    if let Some(w) = a.kw_weight {
        app.keyword_weight = w;
    }
    let mode = a.mode.unwrap_or_else(|| app.default_mode());
    if a.json {
        let query_arg = a.positional[1..].join(" ");
        let (q, k) = if !query_arg.trim().is_empty() {
            (query_arg, a.k)
        } else {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .map_err(|e| e.to_string())?;
            let v: serde_json::Value = serde_json::from_str(&input).map_err(|e| e.to_string())?;
            let q = v["query"].as_str().ok_or("missing query")?.to_owned();
            let k = v["k"].as_u64().unwrap_or(a.k as u64) as usize;
            (q, k)
        };
        // Folded duplicates follow their primary, so the eval still sees every document.
        let mut out: Vec<serde_json::Value> = Vec::new();
        for r in app.search_mode(&q, k, mode)? {
            out.push(serde_json::json!({
                "doc_id": app.relative_path(&r.path),
                "path": app.relative_path(&r.path),
                "kairo_id": r.doc_id,
                "score": r.score,
                "matched": r.matched.label(),
                "header": r.header,
                "snippet": r.snippet,
            }));
            for d in &r.duplicates {
                out.push(serde_json::json!({
                    "doc_id": app.relative_path(&d.path),
                    "kairo_id": d.doc_id,
                    "score": r.score,
                    "duplicate_of": r.doc_id,
                }));
            }
        }
        println!("{}", serde_json::Value::Array(out));
        return Ok(());
    }
    let q = a.positional[1..].join(" ");
    if q.trim().is_empty() {
        return Err("usage: kairo-core search \"<query>\"".into());
    }
    let t = Instant::now();
    let results = app.search_mode(&q, a.k, mode)?;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    println!("{} result(s) in {ms:.1} ms ({mode:?})\n", results.len());
    for (i, r) in results.iter().enumerate() {
        println!("{:>2}. {}  ({})", i + 1, r.path, r.matched.label());
        println!("    {}", r.header);
        println!("    {}", r.snippet);
        for d in &r.duplicates {
            println!("    also as: {}", d.path);
        }
        println!();
    }
    Ok(())
}

fn ask(a: &Args) -> Result<(), String> {
    let backend = if a.cloud {
        answer::Backend::Cloud
    } else {
        answer::Backend::Local
    };
    if a.json {
        // Eval-harness mode: stdin {"question"} → stdout answer JSON.
        let mut input = String::new();
        std::io::stdin()
            .read_to_string(&mut input)
            .map_err(|e| e.to_string())?;
        let v: serde_json::Value = serde_json::from_str(&input).map_err(|e| e.to_string())?;
        let q = v["question"].as_str().ok_or("missing question")?;
        let app = App::open(&a.data)?;
        let ans = app.ask(q, backend, &mut |_| {})?;
        let rel = |n: &usize| {
            ans.sources
                .iter()
                .find(|s| s.n == *n)
                .map(|s| app.relative_path(&s.path))
        };
        let out = serde_json::json!({
            "answer": ans.text,
            "abstained": ans.abstained,
            "cited": ans.cited.iter().filter_map(rel).collect::<Vec<_>>(),
            "sources": ans.sources.iter().map(|s| app.relative_path(&s.path)).collect::<Vec<_>>(),
            "invalid_citations": ans.invalid_citations,
            "sanitized": ans.sanitized,
            "top_rerank": ans.top_rerank,
            "engine": ans.engine,
            "retrieve_ms": ans.retrieve_ms,
            "generate_ms": ans.generate_ms,
            "confidence": ans.confidence.map(|c| c.label()),
            "as_of": ans.as_of,
            "masked_in_reply": ans.masked_in_reply,
            "instructions_removed": ans.instructions_removed(),
            "sentences": ans.sentences.iter().map(|x| serde_json::json!({
                "text": x.text, "status": format!("{:?}", x.status), "missing": x.missing,
            })).collect::<Vec<_>>(),
            "html": render::answer_html(&ans, |p| app.relative_path(p)),
        });
        println!("{out}");
        return Ok(());
    }
    let q = a.positional[1..].join(" ");
    if q.trim().is_empty() {
        return Err("usage: kairo-core ask \"<question>\" [--cloud]".into());
    }
    let app = App::open(&a.data)?;
    if a.cloud {
        eprintln!(
            "(cloud: up to 5 short passages go to your chosen provider with secrets and personal data redacted; see `kairo-core ledger`)"
        );
    }
    let t = Instant::now();
    // Unverified text is never shown: the reply is printed only after the citation check.
    eprintln!("Thinking… (reading your sources, then checking every sentence)");
    let ans = app.ask(&q, backend, &mut |_| {})?;
    use verify::Status;
    if ans.abstained {
        println!("\n{}\n", ans.text);
    } else {
        println!();
        for s in &ans.sentences {
            match s.status {
                Status::Unsupported => {}
                Status::Uncited => println!("⚠ {}  (no source cited)", s.text),
                Status::Corrected => println!("{}  (citation corrected)", s.text),
                _ => println!("{}", s.text),
            }
        }
        println!();
    }
    let removed: Vec<&verify::Sentence> = ans
        .sentences
        .iter()
        .filter(|s| s.status == Status::Unsupported)
        .collect();
    let shown: Vec<&answer::Source> = if ans.abstained {
        ans.sources.iter().take(3).collect()
    } else {
        ans.cited
            .iter()
            .filter_map(|n| ans.sources.iter().find(|s| s.n == *n))
            .collect()
    };
    if !shown.is_empty() {
        println!(
            "{}",
            if ans.abstained {
                "Closest documents:"
            } else {
                "Sources:"
            }
        );
        for s in shown {
            println!("  [{}] {}  {}", s.n, s.path, s.header);
        }
    }
    if let Some(c) = ans.confidence {
        println!(
            "\nConfidence: {}{}",
            c.label(),
            ans.as_of
                .as_ref()
                .map(|d| format!(" · as of {d} (newest cited file)"))
                .unwrap_or_default()
        );
    }
    for r in &removed {
        println!(
            "  ✂ Removed (not in your files: {}): {}",
            r.missing.join(", "),
            r.text
        );
    }
    if !ans.invalid_citations.is_empty() {
        println!(
            "  ! Removed citations to sources that don't exist: {:?}",
            ans.invalid_citations
        );
    }
    if ans.sanitized > 0 {
        println!(
            "  ! Removed {} link(s)/image(s) from the reply.",
            ans.sanitized
        );
    }
    if ans.instructions_removed() > 0 {
        println!(
            "  ! Kairo ignored {} instruction(s) hidden in your documents (possible prompt injection).",
            ans.instructions_removed()
        );
    }
    if ans.masked_in_reply > 0 {
        println!("  ! Masked {} secret(s) in the reply.", ans.masked_in_reply);
    }
    if let Some(path) = &a.html {
        let page = render::page(&q, &render::answer_html(&ans, |p| p.to_string()));
        std::fs::write(path, page).map_err(|e| format!("{path}: {e}"))?;
        println!("  Saved as a safe HTML page: {path}");
    }
    println!(
        "\n{} · {:.1} s total (retrieval {} ms){}",
        ans.engine,
        t.elapsed().as_secs_f64(),
        ans.retrieve_ms,
        ans.top_rerank
            .map(|s| format!(" · best match {s:.1}"))
            .unwrap_or_default()
    );
    if !ans.detail.is_empty() {
        println!("{}", ans.detail);
    }
    Ok(())
}

fn key(a: &Args) -> Result<(), String> {
    use kairo_egress::providers;
    let ids: Vec<&str> = providers::PROVIDERS.iter().map(|p| p.id).collect();
    let usage = format!("usage: kairo-core key set|remove <{}>", ids.join("|"));
    let action = a.positional.get(1).map(String::as_str);
    let p = a
        .positional
        .get(2)
        .and_then(|id| providers::find(id))
        .ok_or(usage.clone())?;
    let dir = &a.data;
    kairo_keys::secure_dir(dir).map_err(|e| e.to_string())?;
    match action {
        Some("set") => {
            eprintln!(
                "Paste your {} API key (from {}) and press Enter. It won't be shown:",
                p.name, p.key_page
            );
            let k = kairo_keys::read_hidden_line().map_err(|e| e.to_string())?;
            answer::save_cloud_key(dir, p.id, &k)?;
            let app = App::open(dir)?;
            app.set_cloud_provider(p.id, None)?;
            println!(
                "Saved, encrypted for your Windows account only (DPAPI). {} now answers cloud questions. Try: kairo-core ask \"...\" --cloud",
                p.name
            );
            Ok(())
        }
        Some("remove") => {
            let existed = answer::remove_cloud_key(dir, p.id)?;
            println!(
                "{}",
                if existed {
                    "Key removed."
                } else {
                    "No key was saved."
                }
            );
            Ok(())
        }
        _ => Err(usage),
    }
}

fn ledger(a: &Args) -> Result<(), String> {
    let app = App::open(&a.data)?;
    let rows = app.store.egress_log(50).map_err(|e| e.to_string())?;
    if rows.is_empty() {
        println!("Nothing has left this machine.");
        return Ok(());
    }
    println!("Requests that left this machine (newest first; content is never stored here):");
    for (ts, r) in rows {
        println!(
            "  {}  {:<26} {:>7} bytes  {} redacted  {} passage(s)  purpose: {}",
            ts / 1000,
            r.destination,
            r.bytes,
            r.redactions,
            r.chunk_ids.len(),
            r.purpose
        );
    }
    Ok(())
}

fn license_cmd(a: &Args) -> Result<(), String> {
    use kairo_core::license::Check;
    let app = App::open(&a.data)?;
    let show = |c: &Check| match c {
        Check::Active(l) => format!(
            "active · {} · {} · {} · expires {}",
            l.plan,
            l.licensee,
            l.id,
            l.expires.as_deref().unwrap_or("never")
        ),
        Check::Expired(l) => format!("expired on {}", l.expires.as_deref().unwrap_or("?")),
        Check::Invalid(why) => format!("invalid: {why}"),
        Check::Missing => "not activated".into(),
        Check::Unconfigured => "this build can't check licence keys".into(),
    };
    match a.positional.get(1).map(String::as_str) {
        Some("activate") => {
            let key = a
                .positional
                .get(2)
                .ok_or("usage: kairo-core license activate <key>")?;
            println!("{}", show(&app.activate_license(key)?));
        }
        Some("remove") => {
            app.remove_license()?;
            println!("Licence removed from this data folder.");
        }
        Some("status") | None => println!("{}", show(&app.license_status())),
        Some(other) => return Err(format!("unknown license command: {other}")),
    }
    Ok(())
}

/// One query per line (blank lines and `#` comments skipped).
fn bench_cmd(a: &Args) -> Result<(), String> {
    let file = a
        .positional
        .get(1)
        .ok_or("usage: kairo-core bench <queries.txt> [--json]")?;
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let queries: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect();
    let mut app = App::open(&a.data)?;
    bench::run(&mut app, &queries, a.json)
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
        "vectors:       {} (+{} deleted, pending compaction)",
        app.vectors.len(),
        app.vectors.dead()
    );
    println!(
        "encryption:    keyword index yes · vectors yes · database {}",
        if kairo_store::encryption_available() {
            "yes (SQLCipher)"
        } else {
            "NO (debug build without sqlcipher)"
        }
    );
    Ok(())
}

fn offline(a: &Args) -> Result<(), String> {
    let app = App::open(&a.data)?;
    match a.positional.get(1).map(String::as_str) {
        Some("on") => app.set_offline(true)?,
        Some("off") => app.set_offline(false)?,
        Some("status") | None => {}
        Some(_) => return Err("usage: kairo-core offline on|off|status".into()),
    }
    println!(
        "Offline mode: {}",
        if app.offline()? {
            "ON (no cloud answers, downloads or update checks)"
        } else {
            "off"
        }
    );
    Ok(())
}

fn models(a: &Args) -> Result<(), String> {
    use kairo_core::models;
    if a.positional.get(1).map(String::as_str) == Some("download") {
        let key = a
            .positional
            .get(2)
            .ok_or("usage: kairo-core models download <name>")?;
        let app = App::open(&a.data)?;
        let gw = app.gateway(kairo_egress::MODEL_ALLOWLIST)?;
        let mut last = Instant::now();
        models::download(&gw, key, &mut |file, done, total| {
            if last.elapsed().as_millis() > 1000 || done == total {
                last = Instant::now();
                eprintln!(
                    "  {file}: {:.1} / {:.1} MB",
                    done as f64 / 1e6,
                    total as f64 / 1e6
                );
            }
        })?;
        println!("{key}: downloaded and SHA-256 verified");
        return Ok(());
    }
    println!(
        "models folder: {}",
        kairo_embed::default_models_dir().display()
    );
    for m in models::status()? {
        println!(
            "  {:<34} {:>8.1} MB  {:<11} {}",
            m.spec.key,
            m.spec.total_bytes() as f64 / 1e6,
            if m.installed {
                "installed"
            } else if m.have_bytes > 0 {
                "partial"
            } else {
                "missing"
            },
            m.spec.purpose
        );
    }
    Ok(())
}

fn system(a: &Args) -> Result<(), String> {
    let s = kairo_core::system::detect(&a.data)?;
    println!(
        "CPU:   {} ({} cores, {} threads)",
        s.cpu, s.cores, s.threads
    );
    println!("RAM:   {:.1} GB", s.ram as f64 / (1u64 << 30) as f64);
    for g in &s.gpus {
        println!(
            "GPU:   {} ({:.1} GB)",
            g.name,
            g.vram as f64 / (1u64 << 30) as f64
        );
    }
    let t = s.tier();
    println!("Tier:  {} - {}", t.label(), t.advice());
    println!("Disk encryption on {}: {}", s.drive, s.disk.label());
    Ok(())
}

fn update_cmd(a: &Args) -> Result<(), String> {
    match a.positional.get(1..5) {
        Some([verb, file, sig, key]) if verb == "verify" => {
            let read = |p: &String| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
            let data = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            kairo_core::update::verify(read(key)?.trim(), read(sig)?.trim(), &data)?;
            println!("signature OK: {file}");
            Ok(())
        }
        _ => Err("usage: kairo-core update verify <file> <file.sig> <key.pub>".into()),
    }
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
        Some("embed") => embed(&args),
        Some("ask") => ask(&args),
        Some("key") => key(&args),
        Some("ledger") => ledger(&args),
        Some("stats") => stats(&args),
        Some("offline") => offline(&args),
        Some("models") => models(&args),
        Some("system") => system(&args),
        Some("update") => update_cmd(&args),
        Some("bench") => bench_cmd(&args),
        Some("license") => license_cmd(&args),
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
