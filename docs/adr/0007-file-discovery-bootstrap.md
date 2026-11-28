# ADR-0007: Bootstrap file discovery with a parallel directory walk, not the Windows Search index

- **Status:** Accepted (spike SP-4). Revisit after SP-8 on slow disks
- **Date:** 2026-11-27
- **Related:** README §5.1, §9.1, §19; backlog S4; spike code `spikes/sp4-search/`

## Context
Kairo should offer file-name search within a minute of installation, before content indexing finishes. The plan assumed reading the Windows Search index (OLE DB provider `Search.CollatorDSO`) would be the fastest way, with a directory walk as fallback.

## Options tested
1. **Windows Search index via OLE DB from Rust** (`windows` crate: `IDataInitialize` → `ICommandText` → `IRowset`, batched 1,000 rows, path + size + modified)
2. **Parallel directory walk** in Rust: N threads sharing a work queue, `std::fs::read_dir` (size and modified time come from the directory listing on Windows, so there's no extra syscall per file), Kairo default exclusions, symlinks/junctions never followed

## Evidence (Windows 11, 16 logical cores, Samsung NVMe SSD, release build)

| Scope | Windows Search index | Parallel walk |
|---|---|---|
| `%USERPROFILE%` (indexed) | **15.7 s** for 399,008 rows (first 1,000 after 207 ms); 202,331 after Kairo exclusions | **2.0 s** first run, **0.37–0.46 s** warm; 227,214 files |
| Coverage of what's on disk (after exclusions) | **89.0%**. Missing 24,884 files (e.g. all 3,694 `.rs` files, many `.pyi`, `.md`, `.jpg`) | 100% |
| `D:\Projects` (not in crawl scope) | **0 files** (`IncludedInCrawlScope = false`) | 5,465 files in 0.03 s |
| Index staleness | 1 deleted file still listed, 2 files with outdated size | n/a (reads live disk) |
| PowerShell ADO baseline | Timed out after 30 s (COM late binding, row by row) | n/a |

**Walk cold vs warm** (folders not scanned earlier in the session):

| Folder | Run 1 (cold-ish) | Run 2 (warm) |
|---|---|---|
| `C:\Program Files (x86)`: 58,695 files | 0.73 s (81k files/s) | 0.10 s (608k files/s) |
| `C:\Windows\System32`: 24,747 files | 0.16 s (157k files/s) | 0.04 s (591k files/s) |

**Thread scaling** (warm, 227k files): 1 → 1.27 s · 2 → 0.81 s · 4 → 0.43 s · **8 → 0.37 s** · 16 → 0.46 s

> Limitation: a *truly* cold cache needs a reboot. Measurements above are "first scan this session". SP-8 repeats this on a cheap laptop (SATA SSD / eMMC / HDD), and a post-reboot run is listed in `manual_steps.md`.

## Decision
- **Discovery uses the parallel walk only.** No Windows Search / OLE DB dependency in the MVP.
- Walker settings: **`min(logical cores, 8)` threads**; exclusions from `config/exclusions.yaml` applied while walking (excluded directories are never entered); **symlinks and junctions never followed**; metadata from the directory listing; access-denied folders counted and shown as skip reasons.
- First-run flow: walk all selected folders (seconds) → file-name search available immediately → content indexing proceeds by priority (README §9.2).
- Ongoing changes come from the file watcher; a low-priority re-walk runs at idle to catch missed events.

## Why not the index
- **Slower** (8× on this machine), even with batched native access
- **Incomplete**: misses non-indexed drives entirely and ~11% of files in indexed folders (file types the indexer skips)
- **Stale** at the edges, and depends on a service users or IT may disable
- Requires a sizable COM/OLE DB code path (the `windows` crate's `GetNextRows` binding needed a workaround). That's less code to maintain and audit

## Consequences
- ✅ Simpler architecture, no dependency on the WSearch service, works on any drive
- ✅ Discovery in seconds on SSD machines
- ⚠️ On spinning HDDs a cold walk may be much slower. If SP-8 shows > 60 s for 100k files, reconsider: index as a *hint* for HDD machines only, or NTFS USN-journal enumeration (needs admin; not planned)
- ⚠️ Backlog S4 changes from "OS index bootstrap" to "parallel walk bootstrap"
- 🔁 Phase 1: port the walker into `kairo-ingest` with OneDrive placeholder detection (SP-7) and the full exclusion config
