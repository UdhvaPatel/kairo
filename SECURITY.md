# Security Policy

Kairo holds people's most private files. Security is the product, not a feature.

## Reporting a vulnerability

**Please do not open a public issue for security problems.**

- Email: `security@kairo.<domain>` *(to be set up once the domain is registered)*
- Include: affected version, steps to reproduce, impact, and any proof-of-concept
- We will acknowledge within **3 business days** and give a fix timeline within **10 business days**
- We support coordinated disclosure and will credit reporters who wish to be named
- A paid bug bounty will start after v1.0

## Supported versions

| Version | Supported |
|---|---|
| Latest release | ✅ |
| Previous minor release | ✅ (security fixes for 90 days) |
| Older | ❌ |

## Security design summary

Full details: [README §14](README.md#14-security-design) and [`docs/threat-model.md`](docs/threat-model.md).

- **Local by default.** No content leaves the device unless the user enables a cloud privacy level for a workspace.
- **One door out.** All network traffic goes through a single egress gateway with a host allowlist and a user-visible ledger.
- **No TCP ports** between Kairo's own processes (IPC and named pipes only).
- **Sandboxed file parsing.** Parsers run in low-privilege processes with no network and strict resource limits.
- **The LLM has no tools and no network.** Any action needs policy approval and user confirmation.
- **Safe rendering.** No raw HTML, no remote images, links require confirmation, strict CSP.
- **Encrypted at rest.** SQLCipher for metadata and text; encrypted index storage (v1).
- **Signed updates and hash-pinned models.** No pickle model files, ever.

## Rules for contributors

- Never commit secrets, real user data, or real customer documents
- Every PR completes the security checklist in the PR template
- Changes to `kairo-egress`, `kairo-policy`, `kairo-sandbox`, `kairo-parse`, `kairo-mcp` or the renderer need a second reviewer
- The evaluation **attack set must pass with 0 failures** before merge
