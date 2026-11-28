# ADR-0010: Detect cloud placeholders from directory-listing attributes; never open a file before checking

- **Status:** Accepted (spike SP-7, OneDrive). Dropbox / Google Drive still to verify
- **Date:** 2026-11-27
- **Related:** README §9.1, §14.2 (T16); `config/exclusions.yaml`; backlog S6; spike code `spikes/sp7-placeholders/`

## Context
OneDrive, Dropbox, Google Drive and iCloud show "online-only" files that look local but download when accessed. If Kairo's indexer touches them, it could silently download a user's whole cloud drive (bandwidth, disk, cost, and Windows may notify the user that Kairo is downloading files). We need to know which operations are safe and how to detect placeholders reliably.

## Method
A OneDrive folder with 1,000 synthetic files made online-only ("Free up space"). A file that gets downloaded loses `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`, so attribute snapshots (taken from directory listings) before and after each operation show exactly which operation caused downloads. Risky operations were limited to 3–100 files.

## Evidence (Windows 11, OneDrive personal, Files On-Demand)

Online-only files report attributes **`0x00500020` = `RECALL_ON_DATA_ACCESS | UNPINNED | ARCHIVE`** in the directory listing. 1,000 of 1,000 were detected. (`REPARSE_POINT` is *not* visible in the listing data, so don't rely on it.)

| Operation | Files | Time | Downloads triggered |
|---|---|---|---|
| 1. Directory listing + metadata (Kairo's walker, `read_dir` find data) | 1,000 × 3 | 9 ms | **0** ✅ |
| 2. `std::fs::metadata` (opens an attribute-only handle) | 100 | 2 ms | **0** ✅ |
| 3. Open with `FILE_READ_ATTRIBUTES` access only | 100 | 3 ms | **0** ✅ |
| 4. **Open for read, without reading any bytes** | 10 | 3.1 s | **10** ⚠️ |
| 5. Read 1 byte (what hashing/parsing does) | 3 | 0.9 s | **3** ⚠️ |
| 6. Open + read with `FILE_FLAG_OPEN_NO_RECALL` | 3 | 0.9 s | **3** ⚠️ flag ignored by OneDrive |

After download, files report `0x00000020` and the detector correctly treats them as normal local files.

### Key findings
1. **Merely opening a file with read access downloads it.** The check must happen *before* any read-access open.
2. **`FILE_FLAG_OPEN_NO_RECALL` does not prevent OneDrive downloads.** It can't be used as a safety net.
3. Directory listings and attribute-only opens are completely safe and fast.
4. Downloads cost ~0.3 s per small file, so an accidental scan of a large cloud folder would be slow and noisy as well as wasteful.

## Decision
- **Rule (enforced in `kairo-ingest`):** a file may be opened with read access only after `is_cloud_placeholder(attrs) == false`, where `attrs` come from the directory listing **or** from a handle opened with `FILE_READ_ATTRIBUTES` only.
  ```
  is_cloud_placeholder = attrs & (RECALL_ON_DATA_ACCESS | RECALL_ON_OPEN | OFFLINE) != 0
  ```
- **Re-check immediately before reading** via an attribute-only handle (the file may have been made online-only since discovery). The remaining race window is microseconds; the worst case is one file downloading, which is acceptable (not a security issue).
- This covers *every* read path: hashing, parsing, file-watcher change events (OneDrive sync generates many), re-walks, the built-in viewer (viewer may open on explicit user click, with a notice "this file will download from OneDrive").
- Placeholders are **listed** (name, size, date → file-name search works) but their **content isn't indexed**. The UI shows "Online-only: 987 files (not downloaded)" with an opt-in.
- **Opt-in "Include online-only files"** per folder: downloads throttled (default ≤ 2 files/s and a daily MB cap), paused on metered connections and battery.
- Unit test: a fake attribute provider asserts that no read-open happens for placeholder attributes; integration test re-runs this spike's checks on a real OneDrive folder before each release.

## Consequences
- ✅ Indexing a OneDrive folder never downloads anything by default
- ✅ File-name search still covers online-only files
- ⚠️ Every read path must go through one guarded `open_for_read()` helper. Lint/review rule: no direct `File::open` in `kairo-ingest`/`kairo-parse` broker code
- ⚠️ Not yet verified: **Dropbox, Google Drive, iCloud for Windows**, OneDrive for Business/SharePoint libraries. Same Cloud Files API is expected, but test each before claiming support
- 🔁 Phase 1: investigate whether the Windows Cloud Files API offers a supported per-process way to block hydration (as defense in depth); confirm whether Windows shows a "Kairo is downloading files" notification when hydration happens
