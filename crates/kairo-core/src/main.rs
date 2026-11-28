//! Kairo core daemon (Phase 1, in progress).
//!
//! Commands so far:
//!   kairo-core --version
//!   kairo-core scan <folder>    discovery + filters report (counts only, no file names)

use kairo_ingest::filters::Filters;
use kairo_ingest::walk::{default_threads, walk};
use kairo_ingest::{Decision, Reason};
use std::collections::BTreeMap;
use std::process::ExitCode;
use std::time::Instant;

fn version() -> String {
    format!("kairo-core {}", env!("CARGO_PKG_VERSION"))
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
        kairo_ingest::walk::usable_cpus()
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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") | None => {
            println!("{}", version());
            ExitCode::SUCCESS
        }
        Some("scan") => match args.get(1) {
            Some(folder) => match scan(folder) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            },
            None => {
                eprintln!("usage: kairo-core scan <folder>");
                ExitCode::from(2)
            }
        },
        Some(other) => {
            eprintln!("unknown command: {other}\nusage: kairo-core [--version | scan <folder>]");
            ExitCode::from(2)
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
}
