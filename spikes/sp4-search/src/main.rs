//! SP-4 spike: list files from the Windows Search index (OLE DB) vs a fast parallel walk.
//!
//!   sp4-search index <folder>     file list from Windows Search (+ is the folder in crawl scope?)
//!   sp4-search walk <folder>      parallel directory walk with Kairo's default exclusions
//!   sp4-search compare <folder>   both, plus overlap/freshness (counts only)
//!
//! PRIVACY: prints counts, timings and extension histograms only, never file names.

#[cfg(not(windows))]
fn main() {
    eprintln!("SP-4 is Windows-only.");
}

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(cmd), Some(folder)) = (args.first(), args.get(1)) else {
        eprintln!("usage: sp4-search index|walk|compare <folder>");
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    match cmd.as_str() {
        "index" => {
            report_index(&folder);
        }
        "walk" => {
            report_walk(&folder);
        }
        "compare" => {
            let idx = report_index(&folder);
            let walk = report_walk(&folder);
            if let Some(idx) = idx {
                compare(&idx, &walk);
            }
        }
        _ => eprintln!("unknown command"),
    }
}

#[derive(Clone)]
#[allow(dead_code)]
struct FileMeta {
    path_lc: String,
    size: u64,
    modified: u64, // FILETIME (100 ns since 1601)
}

/// Default directory exclusions (subset of config/exclusions.yaml).
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    ".svn",
    ".hg",
    "dist",
    "build",
    "out",
    "target",
    "bin",
    "obj",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    ".gradle",
    ".idea",
    ".vscode",
    ".next",
    ".cache",
    "$recycle.bin",
    "system volume information",
    "appdata",
    ".ssh",
    ".aws",
    ".azure",
    ".gnupg",
    ".kube",
    ".docker",
];

fn excluded(path_lc: &str) -> bool {
    path_lc
        .split(['\\', '/'])
        .any(|seg| SKIP_DIRS.contains(&seg))
}

fn ext_of(path_lc: &str) -> String {
    let name = path_lc.rsplit(['\\', '/']).next().unwrap_or("");
    match name.rsplit_once('.') {
        Some((_, e)) if !e.is_empty() && e.len() <= 8 => e.to_string(),
        _ => "(none)".into(),
    }
}

fn histogram(files: &[FileMeta], top: usize) -> String {
    let mut m = std::collections::HashMap::<String, usize>::new();
    for f in files {
        *m.entry(ext_of(&f.path_lc)).or_default() += 1;
    }
    let mut v: Vec<_> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.into_iter()
        .take(top)
        .map(|(e, n)| format!("{e}:{n}"))
        .collect::<Vec<_>>()
        .join(" ")
}

// ===================================================================== index

#[cfg(windows)]
fn report_index(folder: &std::path::Path) -> Option<Vec<FileMeta>> {
    println!("== Windows Search index: {}", redact(folder));
    match search::scope_info(folder) {
        Ok((included, items, status)) => {
            println!("   crawl scope includes folder: {included} | catalog items: {items} | catalog status: {status}")
        }
        Err(e) => println!("   crawl scope query failed: {e}"),
    }
    let t = std::time::Instant::now();
    match search::query(folder) {
        Ok((files, first_batch_ms)) => {
            let el = t.elapsed();
            let kept: Vec<FileMeta> = files
                .iter()
                .filter(|f| !excluded(&f.path_lc))
                .cloned()
                .collect();
            println!(
                "   {} files in {:.2} s (first 1,000 rows after {first_batch_ms} ms) | {:.0} files/s | after Kairo exclusions: {}",
                files.len(),
                el.as_secs_f64(),
                files.len() as f64 / el.as_secs_f64().max(1e-9),
                kept.len()
            );
            println!("   top extensions: {}", histogram(&kept, 10));
            Some(kept)
        }
        Err(e) => {
            println!("   index query FAILED: {e}  → fallback to walk");
            None
        }
    }
}

fn redact(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    match std::env::var("USERPROFILE") {
        Ok(home) if s.to_lowercase().starts_with(&home.to_lowercase()) => {
            format!("%USERPROFILE%{}", &s[home.len()..])
        }
        _ => s,
    }
}

#[cfg(windows)]
mod search {
    //! Minimal OLE DB client for the Windows Search provider (Search.CollatorDSO).
    use super::FileMeta;
    use std::ffi::c_void;
    use std::mem::{offset_of, ManuallyDrop};
    use windows::core::{Interface, BOOL, GUID, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Search::*;

    const DBPART_VALUE: u32 = 1;
    const DBPART_LENGTH: u32 = 2;
    const DBPART_STATUS: u32 = 4;
    const DBTYPE_WSTR: u16 = 130;
    const DBTYPE_BYREF: u16 = 0x4000;
    const DBTYPE_UI8: u16 = 21;
    const DBTYPE_FILETIME: u16 = 64;
    const DBACCESSOR_ROWDATA: u32 = 2;
    const DBSTATUS_S_OK: u32 = 0;
    const BATCH: isize = 1000;
    // DBGUID_DEFAULT {C8B521FB-5CF3-11CE-ADE5-00AA0044773D}
    const DBGUID_DEFAULT_: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);

    #[repr(C)]
    #[derive(Default)]
    struct Row {
        path_status: u32,
        path_len: usize,
        path: usize, // *mut u16 (provider-allocated, freed with CoTaskMemFree)
        size_status: u32,
        size: u64,
        mod_status: u32,
        modified: u64,
    }

    fn binding(
        ordinal: usize,
        value: usize,
        length: Option<usize>,
        status: usize,
        wtype: u16,
    ) -> DBBINDING {
        DBBINDING {
            iOrdinal: ordinal,
            obValue: value,
            obLength: length.unwrap_or(0),
            obStatus: status,
            pTypeInfo: ManuallyDrop::new(None),
            pObject: std::ptr::null_mut(),
            pBindExt: std::ptr::null_mut(),
            dwPart: DBPART_VALUE | DBPART_STATUS | if length.is_some() { DBPART_LENGTH } else { 0 },
            dwMemOwner: 0, // client owned
            eParamIO: 0,
            cbMaxLen: 0,
            dwFlags: 0,
            wType: wtype,
            bPrecision: 0,
            bScale: 0,
        }
    }

    fn url_of(folder: &std::path::Path) -> String {
        format!("file:{}", folder.display().to_string().replace('\\', "/"))
    }

    pub fn scope_info(folder: &std::path::Path) -> windows::core::Result<(bool, i32, String)> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mgr: ISearchManager = CoCreateInstance(&CSearchManager, None, CLSCTX_LOCAL_SERVER)?;
            let cat = mgr.GetCatalog(&HSTRING::from("SystemIndex"))?;
            let scope = cat.GetCrawlScopeManager()?;
            let url = HSTRING::from(format!("{}/", url_of(folder)));
            let included: BOOL = scope.IncludedInCrawlScope(&url)?;
            let items = cat.NumberOfItems()?;
            let mut status = CatalogStatus::default();
            let mut reason = CatalogPausedReason::default();
            cat.GetCatalogStatus(&mut status, &mut reason)?;
            Ok((included.as_bool(), items, format!("{}", status.0)))
        }
    }

    pub fn query(folder: &std::path::Path) -> windows::core::Result<(Vec<FileMeta>, u128)> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let init: IDataInitialize =
                CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
            let mut ds: Option<windows::core::IUnknown> = None;
            let conn = HSTRING::from(
                "Provider=Search.CollatorDSO;Extended Properties='Application=Windows';",
            );
            init.GetDataSource(
                None,
                CLSCTX_INPROC_SERVER.0,
                PCWSTR(conn.as_ptr()),
                &IDBInitialize::IID,
                &mut ds,
            )?;
            let ds =
                ds.ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?;
            let dbinit: IDBInitialize = ds.cast()?;
            dbinit.Initialize()?;
            let create_session: IDBCreateSession = dbinit.cast()?;
            let session = create_session.CreateSession(None, &IDBCreateCommand::IID)?;
            let create_cmd: IDBCreateCommand = session.cast()?;
            let cmd = create_cmd.CreateCommand(None, &ICommandText::IID)?;
            let text: ICommandText = cmd.cast()?;

            let sql = format!(
                "SELECT System.ItemPathDisplay, System.Size, System.DateModified FROM SYSTEMINDEX \
                 WHERE SCOPE='{}' AND System.FileAttributes <> ALL BITWISE 16",
                url_of(folder)
            );
            let sqlw = HSTRING::from(sql);
            text.SetCommandText(&DBGUID_DEFAULT_, PCWSTR(sqlw.as_ptr()))?;

            let t0 = std::time::Instant::now();
            let mut rowset_unk: Option<windows::core::IUnknown> = None;
            text.Execute(None, &IRowset::IID, None, None, Some(&mut rowset_unk))?;
            let rowset: IRowset = rowset_unk
                .ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?
                .cast()?;
            let accessor_if: IAccessor = rowset.cast()?;
            let bindings = [
                binding(
                    1,
                    offset_of!(Row, path),
                    Some(offset_of!(Row, path_len)),
                    offset_of!(Row, path_status),
                    DBTYPE_WSTR | DBTYPE_BYREF,
                ),
                binding(
                    2,
                    offset_of!(Row, size),
                    None,
                    offset_of!(Row, size_status),
                    DBTYPE_UI8,
                ),
                binding(
                    3,
                    offset_of!(Row, modified),
                    None,
                    offset_of!(Row, mod_status),
                    DBTYPE_FILETIME,
                ),
            ];
            let mut haccessor = HACCESSOR::default();
            accessor_if.CreateAccessor(
                DBACCESSOR_ROWDATA,
                bindings.len(),
                bindings.as_ptr(),
                std::mem::size_of::<Row>(),
                &mut haccessor,
                None,
            )?;

            let mut out = Vec::new();
            let mut first_batch_ms = 0;
            loop {
                let mut obtained: usize = 0;
                // windows-rs derives cRows from the slice length and passes the slice pointer as
                // HROW**; the provider allocates the row array and stores it in slot[0].
                let mut slot: Vec<*mut usize> = vec![std::ptr::null_mut(); BATCH as usize];
                let hr = rowset.GetNextRows(0, 0, &mut obtained, &mut slot);
                let hrows = slot[0];
                if obtained == 0 {
                    if !hrows.is_null() {
                        CoTaskMemFree(Some(hrows as *const c_void));
                    }
                    if let Err(e) = hr {
                        // DB_S_ENDOFROWSET is a success code; real errors surface here.
                        if e.code().is_err() {
                            return Err(e);
                        }
                    }
                    break;
                }
                if out.is_empty() {
                    first_batch_ms = t0.elapsed().as_millis();
                }
                let rows = std::slice::from_raw_parts(hrows, obtained);
                for &h in rows {
                    let mut r = Row::default();
                    if rowset
                        .GetData(h, haccessor, (&mut r as *mut Row).cast())
                        .is_ok()
                        && r.path_status == DBSTATUS_S_OK
                        && r.path != 0
                    {
                        let p = r.path as *mut u16;
                        let s =
                            String::from_utf16_lossy(std::slice::from_raw_parts(p, r.path_len / 2));
                        CoTaskMemFree(Some(p as *const c_void));
                        out.push(FileMeta {
                            path_lc: s.to_lowercase(),
                            size: if r.size_status == DBSTATUS_S_OK {
                                r.size
                            } else {
                                0
                            },
                            modified: if r.mod_status == DBSTATUS_S_OK {
                                r.modified
                            } else {
                                0
                            },
                        });
                    } else if r.path != 0 {
                        CoTaskMemFree(Some(r.path as *const c_void));
                    }
                }
                let _ = rowset.ReleaseRows(
                    obtained,
                    hrows,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                CoTaskMemFree(Some(hrows as *const c_void));
            }
            let _ = accessor_if.ReleaseAccessor(haccessor, None);
            Ok((out, first_batch_ms))
        }
    }
}

// ===================================================================== walk

fn report_walk(folder: &std::path::Path) -> Vec<FileMeta> {
    println!("== Parallel walk: {}", redact(folder));
    let threads = std::env::var("SP4_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .min(16)
        });
    let t = std::time::Instant::now();
    let (files, dirs, denied, skipped_links) = walk::run(folder, threads);
    let el = t.elapsed();
    println!(
        "   {} files, {} dirs in {:.2} s ({threads} threads) | {:.0} files/s | access-denied dirs: {denied} | links/junctions skipped: {skipped_links}",
        files.len(),
        dirs,
        el.as_secs_f64(),
        files.len() as f64 / el.as_secs_f64().max(1e-9)
    );
    println!("   top extensions: {}", histogram(&files, 10));
    files
}

mod walk {
    use super::{FileMeta, SKIP_DIRS};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};

    struct Queue {
        items: Mutex<(Vec<PathBuf>, usize)>, // (pending dirs, active workers)
        cv: Condvar,
    }

    pub fn run(root: &std::path::Path, threads: usize) -> (Vec<FileMeta>, usize, usize, usize) {
        let q = Arc::new(Queue {
            items: Mutex::new((vec![root.to_path_buf()], 0)),
            cv: Condvar::new(),
        });
        let dirs = Arc::new(AtomicUsize::new(0));
        let denied = Arc::new(AtomicUsize::new(0));
        let links = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..threads {
            let (q, dirs, denied, links) = (q.clone(), dirs.clone(), denied.clone(), links.clone());
            handles.push(std::thread::spawn(move || {
                let mut local = Vec::new();
                loop {
                    let dir = {
                        let mut g = q.items.lock().unwrap();
                        loop {
                            if let Some(d) = g.0.pop() {
                                g.1 += 1;
                                break Some(d);
                            }
                            if g.1 == 0 {
                                break None;
                            }
                            g = q.cv.wait(g).unwrap();
                        }
                    };
                    let Some(dir) = dir else {
                        q.cv.notify_all();
                        break;
                    };
                    dirs.fetch_add(1, Ordering::Relaxed);
                    let mut found_dirs = Vec::new();
                    match std::fs::read_dir(&dir) {
                        Err(_) => {
                            denied.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(rd) => {
                            for e in rd.flatten() {
                                let Ok(ft) = e.file_type() else { continue };
                                if ft.is_symlink() {
                                    // symlinks and junctions: never followed (loops, escapes)
                                    links.fetch_add(1, Ordering::Relaxed);
                                    continue;
                                }
                                let name = e.file_name().to_string_lossy().to_lowercase();
                                if ft.is_dir() {
                                    if !SKIP_DIRS.contains(&name.as_str()) {
                                        found_dirs.push(e.path());
                                    }
                                } else if let Ok(md) = e.metadata() {
                                    // On Windows this metadata comes from the directory listing (no extra syscall).
                                    use std::os::windows::fs::MetadataExt;
                                    local.push(FileMeta {
                                        path_lc: e.path().to_string_lossy().to_lowercase(),
                                        size: md.file_size(),
                                        modified: md.last_write_time(),
                                    });
                                }
                            }
                        }
                    }
                    let mut g = q.items.lock().unwrap();
                    g.0.extend(found_dirs);
                    g.1 -= 1;
                    q.cv.notify_all();
                }
                local
            }));
        }
        let mut all = Vec::new();
        for h in handles {
            all.extend(h.join().unwrap());
        }
        (
            all,
            dirs.load(Ordering::Relaxed),
            denied.load(Ordering::Relaxed),
            links.load(Ordering::Relaxed),
        )
    }
}

// ===================================================================== compare

fn compare(index: &[FileMeta], walk: &[FileMeta]) {
    use std::collections::HashMap;
    let idx: HashMap<&str, &FileMeta> = index.iter().map(|f| (f.path_lc.as_str(), f)).collect();
    let disk: HashMap<&str, &FileMeta> = walk.iter().map(|f| (f.path_lc.as_str(), f)).collect();
    let both = idx.keys().filter(|k| disk.contains_key(*k)).count();
    let only_disk: Vec<FileMeta> = walk
        .iter()
        .filter(|f| !idx.contains_key(f.path_lc.as_str()))
        .cloned()
        .collect();
    let only_idx: Vec<FileMeta> = index
        .iter()
        .filter(|f| !disk.contains_key(f.path_lc.as_str()))
        .cloned()
        .collect();
    let stale_meta = idx
        .iter()
        .filter_map(|(k, i)| disk.get(k).map(|d| (i, d)))
        .filter(|(i, d)| i.size != d.size)
        .count();
    println!("== Comparison (after Kairo exclusions)");
    println!(
        "   on disk: {} | in index: {} | in both: {} ({:.1}% of disk covered by index)",
        walk.len(),
        index.len(),
        both,
        100.0 * both as f64 / walk.len().max(1) as f64
    );
    println!(
        "   on disk but NOT in index: {} | top: {}",
        only_disk.len(),
        histogram(&only_disk, 8)
    );
    println!(
        "   in index but NOT on disk (stale/deleted or path differences): {} | top: {}",
        only_idx.len(),
        histogram(&only_idx, 8)
    );
    println!("   in both but size differs (index metadata stale): {stale_meta}");
}
