# ADR-0006: Parse documents in an AppContainer + Job Object worker (low integrity alone is not enough)

- **Status:** Accepted (spike SP-3 passed)
- **Date:** 2026-11-27
- **Related:** README §8.2, §14.2 (T3, T17), §14.5; spike code `spikes/sp3-sandbox/`

## Context
Document parsers (PDF, DOCX, XLSX…) are the largest attack surface in Kairo: they process untrusted bytes from any file the user indexes. A parser bug must not let a malicious file read other files, write anywhere, reach the network, start programs, or exhaust the machine. The README's first idea was a **low-integrity process + Job Object**.

## Options tested
1. **Plain child process** (baseline, no sandbox)
2. **Low-integrity token + Job Object**
3. **AppContainer (zero capabilities) + Job Object**

All three ran the same probe worker that attempts forbidden actions. The worker is spawned **suspended → assigned to the job → resumed** and inherits **only its three stdio pipes** (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`).

## Evidence (Windows 11, release build, standard user)

### Containment matrix
| Attempt by worker | Plain | Low-integrity + job | **AppContainer + job** |
|---|---|---|---|
| Read a project file | ALLOWED | **ALLOWED** ❌ | blocked ✅ |
| List user profile folder | ALLOWED | **ALLOWED** ❌ | blocked ✅ |
| Write into project folder | ALLOWED | blocked | blocked ✅ |
| Write into user TEMP | ALLOWED | blocked | own private container temp only (`Packages\<container>\AC\Temp`) ⚠️ |
| Connect to localhost | ALLOWED | **ALLOWED** ❌ | blocked ✅ |
| Connect to the internet | ALLOWED | **ALLOWED** ❌ | blocked ✅ (WSAEACCES) |
| Start a child process | ALLOWED | blocked (job) | blocked ✅ (job) |

**Key finding:** with low integrity alone, a compromised parser could still **read the user's files and send them to the internet**. Windows integrity levels only prevent writing "up". Low integrity is not a confidentiality boundary.

### Resource limits (both sandboxed modes)
| Attack | Result |
|---|---|
| Allocate 4 GB | Killed at **511 MB** peak (limit 512 MB), exit `0xC0000409` |
| Infinite loop | Broker timeout killed it on schedule (job terminate) |
| Parser crash (simulated `abort`) | Contained, exit `0xC0000409`; broker restarted the worker; next file parsed fine |
| Parser hang (simulated) | Killed at 10 s timeout; worker restarted; next file parsed fine |

### Malicious / malformed corpus (AppContainer, reused worker)
| File | Outcome |
|---|---|
| DOCX with XXE (`file:///C:/Windows/win.ini`) | Rejected: DOCTYPE not allowed |
| DOCX "billion laughs" entity bomb | Rejected: DOCTYPE not allowed |
| DOCX zip bomb (1 GiB inflated) | Rejected: declared size above 50 MB limit (plus a hard `take()` cap on actual bytes) |
| DOCX not a zip / missing `document.xml` | Rejected cleanly |
| PDF empty / truncated / random garbage | Rejected by PDFium (`FormatError`) |
| PDF with 200,000-deep nested arrays | Parsed safely (45 ms) |
| PDF with 20,000 pages | Parsed in 350 ms, peak 47 MB |

### Performance
| Measure | Result |
|---|---|
| Worker spawn (AppContainer) | 1.6–60 ms (varies; includes antivirus scan of a new process) |
| Parse, **reused** worker, small PDF/DOCX | **median 0.8 ms** (plain, unsandboxed: 0.7 ms → sandbox overhead negligible) |
| Parse, **fresh** worker per file | median 17.5 ms (dominated by loading PDFium each time) |
| Worker memory, normal docs | ~3 MB |
| PDFium in AppContainer | Works (text extraction; fonts readable from system folders) |

## Decision
1. **All parsing runs in an AppContainer worker with zero capabilities**, inside a Job Object with:
   - `KILL_ON_JOB_CLOSE`, `ACTIVE_PROCESS = 1` (no child processes), `DIE_ON_UNHANDLED_EXCEPTION` (no crash dialogs)
   - per-process memory limit **512 MB**
   - UI restrictions (no desktop, clipboard, global atoms, system parameters, exit-windows)
2. **The worker never opens files.** The core reads the file (≤ 50 MB) and streams the bytes over the stdin pipe; results come back as length-prefixed JSON on stdout. This keeps the container at zero file access.
3. **Reuse workers** (one per CPU core, up to a cap) and **recycle** each worker after N files (start with N = 200), after any crash/timeout, or after peak memory > 256 MB.
4. **Per-file timeout:** 10 s default (scaled by file size), enforced by the core with job termination.
5. **Parser hardening inside the worker:** DOCX/XLSX/PPTX with a `DOCTYPE` are rejected; decompression has declared-size and actual-size caps; panics are caught and returned as errors.
6. **Low-integrity-only mode is rejected** as a security boundary.

## Consequences
- ✅ A fully compromised parser can't read user files, reach the network, write outside its private folder or start programs
- ✅ Crashes, hangs and memory bombs cost one file, not the app
- ⚠️ **Installer must grant the AppContainer SID read+execute** on the worker exe and `pdfium.dll`. (Program Files grants `ALL APPLICATION PACKAGES` by default; a per-user install under `%LOCALAPPDATA%\Programs` does not.) Grant to Kairo's specific container SID, not to all packages
- ⚠️ **Container private temp is writable:** a compromised worker could stash data between files within its container. Mitigation: wipe the container's `AC` folder on each worker start, and nothing in it is ever read by the core
- ⚠️ **PDFium binary supply chain:** spike used prebuilt `pdfium-binaries` v160.0.8179.0 (`pdfium.dll` sha256 `b9324fe77556753e24443b8ff1d03b39a3aa01ccd6e56e7debb82922438e8965`). Phase 1: pin by hash, track upstream security fixes, and evaluate building PDFium in CI
- ⚠️ Uninstaller must call `DeleteAppContainerProfile`
- 🔁 **Follow-ups (Phase 1):**
  - Fuzz the worker (`cargo-fuzz` on the DOCX/XLSX path; PDFium via a public malformed-PDF corpus)
  - Run on a real-world corpus (SP-8) to measure parse speed per page
  - Test on Windows 10 22H2 and ARM64
  - Check Microsoft Defender interaction (spawn time spikes) and code-signed worker behavior
  - macOS/Linux equivalents (App Sandbox / seccomp+landlock) when those platforms start
