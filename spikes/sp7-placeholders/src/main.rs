//! SP-7: which file operations trigger OneDrive downloads, and can we detect placeholders safely?
//!
//!   sp7-placeholders <test_root>
//!
//! Expects <test_root>/folder_00..folder_09 with online-only files (README step 12).
//! A file that gets downloaded ("hydrated") loses FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
//! so comparing attribute snapshots before/after each step shows exactly what hydrated.

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows-only");
}

#[cfg(windows)]
fn main() {
    imp::run();
}

#[cfg(windows)]
mod imp {
    use std::collections::BTreeMap;
    use std::io::Read;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    const READONLY_ATTR_REPARSE: u32 = 0x0000_0400; // FILE_ATTRIBUTE_REPARSE_POINT
    const OFFLINE: u32 = 0x0000_1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const PINNED: u32 = 0x0008_0000;
    const UNPINNED: u32 = 0x0010_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;

    /// Kairo's rule: skip unless the user opted in to online-only files.
    pub fn is_cloud_placeholder(attrs: u32) -> bool {
        attrs & (RECALL_ON_DATA_ACCESS | RECALL_ON_OPEN | OFFLINE) != 0
    }

    type Snapshot = BTreeMap<PathBuf, u32>;

    /// Attribute snapshot from directory listings only (FindFirstFile data; no file opened).
    fn snapshot(root: &Path) -> Snapshot {
        let mut out = BTreeMap::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let Ok(md) = e.metadata() else { continue };
                if md.is_dir() {
                    stack.push(e.path());
                } else {
                    out.insert(e.path(), md.file_attributes());
                }
            }
        }
        out
    }

    fn hydrated_between(before: &Snapshot, after: &Snapshot) -> usize {
        before
            .iter()
            .filter(|(p, a)| {
                is_cloud_placeholder(**a)
                    && after.get(*p).is_some_and(|b| !is_cloud_placeholder(*b))
            })
            .count()
    }

    fn files_in(root: &Path, folder: &str) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(root.join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        v.sort();
        v
    }

    fn describe(attrs: u32) -> String {
        let mut f = Vec::new();
        for (bit, name) in [
            (RECALL_ON_DATA_ACCESS, "RECALL_ON_DATA_ACCESS"),
            (RECALL_ON_OPEN, "RECALL_ON_OPEN"),
            (OFFLINE, "OFFLINE"),
            (READONLY_ATTR_REPARSE, "REPARSE_POINT"),
            (PINNED, "PINNED"),
            (UNPINNED, "UNPINNED"),
        ] {
            if attrs & bit != 0 {
                f.push(name);
            }
        }
        if f.is_empty() {
            "(none of the cloud flags)".into()
        } else {
            f.join(" | ")
        }
    }

    fn step(root: &Path, name: &str, scope: &str, op: impl FnOnce() -> usize) -> usize {
        let before = snapshot(root);
        let t = Instant::now();
        let touched = op();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let after = snapshot(root);
        let hydrated = hydrated_between(&before, &after);
        println!(
            "| {name} | {scope} | {touched} | {ms:.1} | {} |",
            if hydrated == 0 {
                "0 ✅".to_string()
            } else {
                format!("**{hydrated}** ⚠️ downloaded")
            }
        );
        hydrated
    }

    pub fn run() {
        let root = PathBuf::from(
            std::env::args()
                .nth(1)
                .expect("usage: sp7-placeholders <test_root>"),
        );
        let initial = snapshot(&root);
        let placeholders = initial
            .values()
            .filter(|a| is_cloud_placeholder(**a))
            .count();
        let mut combos: BTreeMap<u32, usize> = BTreeMap::new();
        for a in initial.values() {
            *combos.entry(*a).or_default() += 1;
        }
        println!(
            "Files: {} | detected as online-only placeholders: {placeholders}",
            initial.len()
        );
        for (a, n) in &combos {
            println!("  attrs 0x{a:08X} × {n}: {}", describe(*a));
        }
        if placeholders == 0 {
            println!("\nNo placeholders found. Run \"Free up space\" on the folder first.");
            return;
        }

        println!("\n| Step | Scope | Files touched | ms | Files downloaded by this step |\n|---|---|---|---|---|");

        // 1. Kairo discovery method: directory listing with metadata from find data.
        step(
            &root,
            "1. directory listing + metadata (Kairo walker)",
            "all files, 3×",
            || (0..3).map(|_| snapshot(&root).len()).sum::<usize>() / 3,
        );

        // 2. std::fs::metadata (opens a handle for attributes only).
        step(
            &root,
            "2. std::fs::metadata (attribute handle)",
            "folder_07 (100)",
            || {
                files_in(&root, "folder_07")
                    .iter()
                    .filter(|p| std::fs::metadata(p).is_ok())
                    .count()
            },
        );

        // 3. Open with FILE_READ_ATTRIBUTES only.
        step(
            &root,
            "3. open, FILE_READ_ATTRIBUTES only",
            "folder_06 (100)",
            || {
                files_in(&root, "folder_06")
                    .iter()
                    .filter(|p| {
                        std::fs::OpenOptions::new()
                            .access_mode(FILE_READ_ATTRIBUTES)
                            .open(p)
                            .is_ok()
                    })
                    .count()
            },
        );

        // 4. Open for reading, but read nothing.
        step(
            &root,
            "4. open for read, no bytes read",
            "folder_08 first 10",
            || {
                files_in(&root, "folder_08")
                    .iter()
                    .take(10)
                    .filter(|p| std::fs::File::open(p).is_ok())
                    .count()
            },
        );

        // 5. Read 1 byte (what hashing/parsing would do). EXPECTED to download.
        let h = step(
            &root,
            "5. read 1 byte (= hashing/parsing)",
            "folder_09 first 3",
            || {
                files_in(&root, "folder_09")
                    .iter()
                    .take(3)
                    .filter(|p| {
                        let mut b = [0u8; 1];
                        std::fs::File::open(p)
                            .and_then(|mut f| f.read(&mut b))
                            .is_ok()
                    })
                    .count()
            },
        );

        // 6. Race-free guard: open + read with FILE_FLAG_OPEN_NO_RECALL.
        const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
        let mut outcomes = Vec::new();
        step(
            &root,
            "6. open+read 1 byte with FILE_FLAG_OPEN_NO_RECALL",
            "folder_05 first 3",
            || {
                files_in(&root, "folder_05")
                    .iter()
                    .take(3)
                    .map(|p| {
                        let mut b = [0u8; 1];
                        let r = std::fs::OpenOptions::new()
                            .read(true)
                            .custom_flags(FILE_FLAG_OPEN_NO_RECALL)
                            .open(p)
                            .and_then(|mut f| f.read(&mut b));
                        outcomes.push(match &r {
                            Ok(n) => format!("read returned Ok({n})"),
                            Err(e) => format!("error: {e}"),
                        });
                    })
                    .count()
            },
        );
        println!("   NO_RECALL outcomes: {outcomes:?}");

        // Verify the detector sees the hydrated files as normal local files now.
        let fin = snapshot(&root);
        let now_local: Vec<_> = files_in(&root, "folder_09").into_iter().take(3).collect();
        println!("\nAfter step 5, the {h} read files now report:");
        for p in &now_local {
            let a = fin.get(p).copied().unwrap_or(0);
            println!(
                "  {} → 0x{a:08X} {} → is_cloud_placeholder = {}",
                p.file_name().unwrap().to_string_lossy(),
                describe(a),
                is_cloud_placeholder(a)
            );
        }
        let remaining = fin.values().filter(|a| is_cloud_placeholder(**a)).count();
        println!("\nPlaceholders remaining: {remaining} of {}", fin.len());
    }
}
