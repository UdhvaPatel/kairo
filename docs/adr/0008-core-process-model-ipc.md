# ADR-0008: Core runs as a separate per-user daemon; app connects over a user-only named pipe

- **Status:** Accepted (spike SP-5 passed)
- **Date:** 2026-11-27
- **Related:** README §8.1, §8.5, §14.2 (T4, T11); ADR-0002; spike code `spikes/sp5-ipc/`

## Context
SP-5 had to decide whether `kairo-core` runs **inside** the Tauri app process or as a **separate background daemon**, and prove that the IPC channel is fast and only reachable by the current Windows user.

## Options considered
1. **Core embedded in the Tauri app** (Tauri commands). Simplest, zero IPC cost. But indexing stops whenever the window/tray app exits or crashes, a UI (WebView) crash takes the index down with it, and the core can't run at login without the UI.
2. **Separate per-user daemon + named pipe.** Indexing continues independently; UI crashes don't touch the index; the same channel later serves `kairo-mcp`. Costs a small IPC layer.

Option 1 was **not prototyped**: its main drawback (lifecycle coupling) is structural, not something a benchmark would change, and IPC cost turned out to be negligible.

## Evidence (prototype `spikes/sp5-ipc`, Windows 11, release build, same machine)

| Test | Result | Target | |
|---|---|---|---|
| Round trip latency, 20,000 pings | **p50 18–19 µs · p95 33–37 µs · p99 52–61 µs** · max ~0.5 ms | < 5 ms | ✅ ~150× better |
| Connect + token handshake | ~0.28 ms | n/a | ✅ |
| Daemon memory (idle, no indexes) | **6.3–6.8 MB** working set | < 150 MB budget | ✅ |
| TCP / UDP sockets opened by daemon | **0 / 0** | 0 | ✅ |
| Background work continues across client connect/disconnect | Counter kept increasing between separate clients | Must continue | ✅ |
| Wrong session token | Rejected (`unauthorized`), connection closed | Reject | ✅ |
| Pipe-name squatting (another process creating the name first) | `Access is denied` (first_pipe_instance + DACL) | Fail | ✅ |
| Oversized frame (claims 4 GB) | Connection dropped, no allocation, daemon kept serving | Drop | ✅ |
| Pipe DACL | Only the current user (`FullControl`); remote clients rejected | User only | ✅ |
| Browser access | Browsers have no API to open named pipes; no TCP port exists | Unreachable | ✅ (by design) |

### Unexpected finding: inherited folder permissions are NOT safe
The session-token file, created in `%LOCALAPPDATA%\Kairo\…`, inherited ACEs from `%LOCALAPPDATA%` that granted **Modify** to a third-party sandbox group and another account SID installed on this machine. Any software that widens `%LOCALAPPDATA%` permissions would expose Kairo's data.

**Fix (implemented in the spike and verified):** on first start, Kairo applies a **protected DACL** to its data directory: current user + SYSTEM only, inherited by all children, all inherited entries removed. After the fix: folder ACL = user + SYSTEM (`IsInherited=False`, protected); token file inherits only those two.

## Decision
- `kairo-core` runs as a **separate per-user daemon**, started at login (Task Scheduler "at log on" task or `Run` key; decided in Phase 1), supervised by the app (watchdog restart).
- IPC: **named pipe** `\\.\pipe\kairo-<user SID>`, created with:
  - DACL `D:P(A;;GA;;;<user SID>)` (current user only)
  - `first_pipe_instance(true)` (anti-squatting) and `reject_remote_clients(true)`
  - **per-session random 256-bit token**, constant-time comparison, 2 s handshake timeout
  - length-prefixed JSON frames, **1 MiB max**, protocol version in handshake
  - client PID logged via `GetNamedPipeClientProcessId` (for the audit log)
- **Data directory gets a protected user + SYSTEM DACL before anything is written** (new control, backlog X16).
- JSON framing is fast enough (~19 µs). MessagePack isn't needed now; revisit only if large payloads show up in profiles.

## Consequences
- ✅ Indexing is independent of the UI; UI crashes are isolated
- ✅ The same channel and auth model serve `kairo-mcp` (with scoped capability tokens instead of the session token)
- ⚠️ Two processes to install, start and update together. Updater must stop/restart the daemon cleanly
- ⚠️ Low-integrity parse workers can't write to the medium-integrity pipe (default mandatory label). That's desired, and it means workers talk to the core only through their own anonymous pipes
- 🔁 **Follow-ups for Phase 1:**
  - Watchdog: app restarts the daemon if it stops responding; crash-loop → safe mode (README §20)
  - Test from a **second Windows user account** (not done in the spike: needs another account on the machine)
  - CI test: no listening TCP sockets owned by Kairo processes
  - Port the code into `crates/kairo-ipc` with unit tests; `unsafe` confined to one Windows module
