//! Parallel discovery (ADR-0007): `min(cores, 8)` threads, exclusions applied while walking
//! (excluded folders are never entered), links/junctions never followed, metadata taken from
//! the directory listing (no per-file open, which also keeps cloud placeholders untouched).

use crate::filters::Filters;
use crate::{Decision, Reason};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub size: u64,
    pub mtime_ms: i64,
    pub attrs: u32,
    pub decision: Decision,
}

#[derive(Debug, Default)]
pub struct WalkReport {
    pub files: Vec<FileEntry>,
    pub dirs_scanned: usize,
    /// Counts of skipped folders/links by reason (files are counted via their `decision`).
    pub skipped: BTreeMap<Reason, usize>,
}

impl WalkReport {
    pub fn count(&self, pred: impl Fn(&Decision) -> bool) -> usize {
        self.files.iter().filter(|f| pred(&f.decision)).count()
    }
}

struct Job {
    dir: PathBuf,
    rel: Vec<String>,
}

struct Shared {
    queue: Mutex<(Vec<Job>, usize)>, // (pending, active)
    cv: Condvar,
}

/// Logical processors this process may actually use. Respects the process affinity mask
/// (Job Objects, `start /affinity`, budget-laptop limits). SP-8 found that the core count
/// alone over-subscribes constrained machines.
pub fn usable_cpus() -> usize {
    #[cfg(windows)]
    {
        if let Some(n) = affinity::allowed_cpus() {
            return n.max(1);
        }
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

/// Walker threads: `min(usable CPUs, 8)` (ADR-0007).
pub fn default_threads() -> usize {
    usable_cpus().min(8)
}

#[cfg(windows)]
mod affinity {
    #![allow(unsafe_code)]
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};

    pub fn allowed_cpus() -> Option<usize> {
        let (mut proc_mask, mut sys_mask) = (0usize, 0usize);
        // SAFETY: plain query of the current process's affinity masks.
        let ok =
            unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut proc_mask, &mut sys_mask) };
        (ok != 0 && proc_mask != 0).then(|| proc_mask.count_ones() as usize)
    }
}

pub fn walk(root: &Path, filters: &Filters, threads: usize) -> WalkReport {
    let shared = Arc::new(Shared {
        queue: Mutex::new((
            vec![Job {
                dir: root.to_path_buf(),
                rel: Vec::new(),
            }],
            0,
        )),
        cv: Condvar::new(),
    });
    let filters = Arc::new(filters.clone());
    let handles: Vec<_> = (0..threads.max(1))
        .map(|_| {
            let (shared, filters) = (shared.clone(), filters.clone());
            std::thread::spawn(move || worker(&shared, &filters))
        })
        .collect();
    let mut report = WalkReport::default();
    for h in handles {
        if let Ok(part) = h.join() {
            report.files.extend(part.files);
            report.dirs_scanned += part.dirs_scanned;
            for (k, v) in part.skipped {
                *report.skipped.entry(k).or_default() += v;
            }
        }
    }
    report
}

fn next_job(shared: &Shared) -> Option<Job> {
    let mut g = shared.queue.lock().unwrap_or_else(|p| p.into_inner());
    loop {
        if let Some(j) = g.0.pop() {
            g.1 += 1;
            return Some(j);
        }
        if g.1 == 0 {
            shared.cv.notify_all();
            return None;
        }
        g = shared.cv.wait(g).unwrap_or_else(|p| p.into_inner());
    }
}

fn worker(shared: &Shared, filters: &Filters) -> WalkReport {
    let mut out = WalkReport::default();
    while let Some(job) = next_job(shared) {
        out.dirs_scanned += 1;
        let mut found = Vec::new();
        match std::fs::read_dir(&job.dir) {
            Err(_) => *out.skipped.entry(Reason::AccessDenied).or_default() += 1,
            Ok(rd) => {
                for e in rd.flatten() {
                    let Ok(ft) = e.file_type() else { continue };
                    if ft.is_symlink() {
                        *out.skipped.entry(Reason::Link).or_default() += 1;
                        continue;
                    }
                    let name = e.file_name().to_string_lossy().to_string();
                    if ft.is_dir() {
                        let mut rel = job.rel.clone();
                        rel.push(name.to_lowercase());
                        match filters.dir_decision(&rel) {
                            Some(r) => *out.skipped.entry(r).or_default() += 1,
                            None => found.push(Job { dir: e.path(), rel }),
                        }
                    } else if let Ok(md) = e.metadata() {
                        #[cfg(windows)]
                        let attrs = {
                            use std::os::windows::fs::MetadataExt;
                            md.file_attributes()
                        };
                        #[cfg(not(windows))]
                        let attrs = 0u32;
                        let mtime_ms = md
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        let decision = filters.file_decision(&name, md.len(), attrs);
                        if !matches!(decision, Decision::Skip(_)) {
                            out.files.push(FileEntry {
                                path: e.path(),
                                size: md.len(),
                                mtime_ms,
                                attrs,
                                decision,
                            });
                        } else if let Decision::Skip(r) = decision {
                            *out.skipped.entry(r).or_default() += 1;
                        }
                    }
                }
            }
        }
        let mut g = shared.queue.lock().unwrap_or_else(|p| p.into_inner());
        g.0.extend(found);
        g.1 -= 1;
        shared.cv.notify_all();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn walk_applies_filters() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        fs::create_dir_all(r.join("docs/sub")).unwrap();
        fs::create_dir_all(r.join("app/node_modules/pkg")).unwrap();
        fs::create_dir_all(r.join(".ssh")).unwrap();
        fs::write(r.join("docs/contract.pdf"), b"x").unwrap();
        fs::write(r.join("docs/sub/notes.txt"), b"x").unwrap();
        fs::write(r.join("docs/photo.jpg"), b"x").unwrap();
        fs::write(r.join("docs/.env"), b"KEY=1").unwrap();
        fs::write(r.join("app/node_modules/pkg/index.js"), b"x").unwrap();
        fs::write(r.join(".ssh/id_rsa"), b"x").unwrap();

        let rep = walk(r, &Filters::builtin().unwrap(), 4);
        let names: Vec<String> = rep
            .files
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert!(names.contains(&"contract.pdf".to_string()));
        assert!(names.contains(&"notes.txt".to_string()));
        assert!(
            names.contains(&"photo.jpg".to_string()),
            "media is listed by name"
        );
        assert!(
            !names.contains(&".env".to_string()),
            "secret file must not be listed"
        );
        assert!(
            !names.contains(&"index.js".to_string()),
            "node_modules must not be entered"
        );
        assert!(
            !names.contains(&"id_rsa".to_string()),
            ".ssh must not be entered"
        );
        assert_eq!(rep.count(|d| *d == Decision::Index), 2);
        assert_eq!(rep.skipped.get(&Reason::ExcludedDir), Some(&1));
        assert_eq!(rep.skipped.get(&Reason::NeverIndexDir), Some(&1));
        assert_eq!(rep.skipped.get(&Reason::SecretFile), Some(&1));
    }
}
