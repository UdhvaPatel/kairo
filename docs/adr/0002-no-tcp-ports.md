# ADR-0002: No TCP ports between Kairo's own processes

- **Status:** Accepted
- **Date:** 2026-11-27
- **Related:** README §8.5, §14.2 (T4, T11); backlog X1; spike SP-5

## Context
A common design is a local HTTP API on `127.0.0.1`. Browsers can reach localhost services, and DNS-rebinding and CSRF attacks let malicious websites call them. Session tokens help but are easy to get wrong. Other local processes can also connect to any localhost port.

## Options considered
1. **Localhost HTTP + token + Host/Origin checks**: familiar, but a large attack surface and easy to misconfigure.
2. **Tauri IPC + OS named pipes / Unix domain sockets with current-user ACL**: not reachable from browsers; OS enforces who may connect.
3. **Everything in one process**: simplest, but indexing would stop when the window closes, and isolation is lost.

## Decision
- app ↔ core: Tauri IPC (core embedded) or a named pipe / Unix socket restricted to the current user, plus a per-session token
- core ↔ parse workers / LLM runner: anonymous pipes created at spawn
- AI agent ↔ kairo-mcp: stdio
- kairo-mcp ↔ core: named pipe / Unix socket with a scoped capability token
- **No component opens a listening TCP socket.** Exception: talking to a user's existing Ollama install, treated as an external service.

## Consequences
- ✅ Removes the whole class of browser-to-localhost attacks
- ✅ The OS enforces caller identity
- ⚠️ Slightly more platform-specific code (Windows pipes vs Unix sockets). Wrapped in `kairo-ipc`
- 🔁 CI test: assert no listening TCP sockets owned by Kairo processes
- Embedded vs separate daemon is decided by SP-5
