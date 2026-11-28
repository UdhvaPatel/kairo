# ADR-0009: Encryption at rest: encrypted Tantivy directory, encrypted flat vector store (no LanceDB), DPAPI-wrapped key

- **Status:** Accepted (spike SP-6). SQLCipher build on dev machines pending
- **Date:** 2026-11-27
- **Related:** README §9.3, §14.8, §15.3, §16; threats T6, T15; backlog X10; spike `spikes/sp6-encryption/` (`results_raw.md`)

## Context
Kairo's index holds the same information as the user's documents: text, keyword index, vectors (which can be partly inverted back to text) and graph. Neither Tantivy nor LanceDB encrypts data at rest. Target: search overhead **< 20%**, key never on disk in plaintext. The MVP also needed a disk-encryption check, and the test machine runs **Windows 11 Home** (no BitLocker management UI, no EFS).

## Method
100,000 chunks × 60 words (41.8 MB text, Zipf-distributed vocabulary), 300 two-term queries, i7-12650H laptop, release build.
- **Keyword index:** a custom Tantivy `Directory` wrapping `MmapDirectory`. Files are split into blocks sealed with **XChaCha20-Poly1305**; nonce = 16-byte random per-file prefix + block index; AAD = block index + "is last block" flag (detects reordering and truncation). Block sizes 4/16/64 KiB; read modes: lazy (decrypt on demand, with or without a 256-block cache) and full (decrypt whole file into RAM on open).
- **Vectors:** 384-dim int8 vectors in one encrypted file, loaded into RAM, brute-force top-10 search (plain Rust loop, no SIMD intrinsics).
- **Key:** random 256-bit key wrapped with **Windows DPAPI** (current user).
- **Disk encryption check:** Shell property `System.Volume.BitLockerProtection` (no admin rights needed).
- **SQLCipher:** `rusqlite` with `bundled-sqlcipher-vendored-openssl`.

## Evidence

### Keyword index search (p50 per query; plain mmap = 0.052 ms)
| Encrypted variant | p50 | Overhead | Open |
|---|---|---|---|
| 4K blocks, lazy, no cache | 0.335 ms | +547% | 6.5 ms |
| 4K, lazy, 256-block cache | 0.076 ms | +46% | 1.6 ms |
| 16K, lazy, 256-block cache | 0.058 ms | +12% | 2.0 ms |
| **64K, lazy, 256-block cache** | **0.055 ms** | **+6%** ✅ | 2.6 ms |
| 64K, full decrypt to RAM | 0.043 ms | −17% (RAM is faster than mmap) | 20 ms (12 MB index) |

Build time is unchanged (0.3 → 0.4 s) and file size is identical (12.0 MB). **Without a cache, lazy decryption is 6–12× slower**: Tantivy makes many small reads, so caching decrypted blocks is essential.

### Confidentiality and integrity
| Check | Result |
|---|---|
| Byte entropy: plain index → encrypted | 7.11 → **8.0000 bits/byte**; encrypted files don't compress at all (zlib 100%) vs plain 77% |
| 1 bit flipped in a segment file | **Rejected** (authentication failure on open) |
| Wrong key | **Rejected** |
| Substring "canary" search in raw files | ⚠️ Invalid test: even the plain index showed 0 hits because Tantivy compresses terms. Replaced by the entropy check |

### Vectors (encrypted flat file, brute force)
| Vectors | File | Load + decrypt | Search, 1 thread | Search, 4 threads |
|---|---|---|---|---|
| 100,000 | 38 MB | 53 ms | 7.3 ms | **2.5 ms** |
| 500,000 | 192 MB | 234 ms | 38.6 ms | **11.3 ms** |

### Key wrapping (DPAPI)
32-byte key → 262-byte blob; protect 1.7 ms, unprotect 0.2 ms; key bytes don't appear in the blob; a tampered blob is rejected.

### Disk encryption check (no admin)
`(New-Object -ComObject Shell.Application).NameSpace('C:').Self.ExtendedProperty('System.Volume.BitLockerProtection')` returned **1 (on)** on Windows 11 Home (Device Encryption). The values for "off" and "suspended" still need confirming on another machine.

### SQLCipher
Build **failed** locally: OpenSSL's build requires a native Windows Perl (e.g. Strawberry Perl); Git's MSYS Perl lacks required modules. GitHub's Windows CI runners include Strawberry Perl. **Not yet verified.**

## Decision
1. **Keyword index:** Tantivy with Kairo's **encrypted `Directory`**: XChaCha20-Poly1305, **64 KiB blocks**, lazy decryption with a **shared LRU cache of decrypted blocks** (budget e.g. 64 MB). Full in-RAM decryption is an option for small indexes.
2. **Vectors: drop LanceDB from the MVP.** Store int8 vectors in **encrypted append-only segment files** (same format), load them into RAM and search by brute force. 2.5 ms at 100k and 11 ms at 500k chunks (4 threads, before SIMD) fits the answer lane. Deletions use tombstones plus periodic compaction. Revisit an ANN index (HNSW/IVF) only above ~1M chunks.
3. **SQLite:** keep **SQLCipher** for metadata, chunk text, graph and facts. Dev machines and CI need native Perl. Fallback if the build stays painful: SQLite with application-level encryption of sensitive columns using the same AEAD.
4. **Keys:** one random 256-bit **master key** per install, **wrapped with DPAPI** (current user) and stored in the protected data folder (ADR-0008). Per-store subkeys are derived with HKDF. **"Forget everything" deletes the wrapped key**, which makes all data unreadable instantly (crypto-shredding, README §15.3).
5. **MVP disk-encryption check:** read `System.Volume.BitLockerProtection` for the data drive; warn when it's off.

## Consequences
- ✅ All three stores are encrypted, with +6% keyword-search overhead and no measurable vector-search cost after load
- ✅ One less dependency (LanceDB) and one crypto format for keyword files, vectors and backups
- ✅ Tampering and wrong keys are detected, not silently misread
- ⚠️ **DPAPI ties the key to the Windows account.** If an administrator resets the user's password (instead of the user changing it), DPAPI keys can be lost. The index is rebuildable from source files; **user corrections/facts need the separate encrypted backup** (README §20) with a user-held recovery key
- ⚠️ Decrypted blocks and vectors live in RAM while Kairo runs (expected; same for any app reading the data). Avoid writing them to swap-visible temp files
- ⚠️ The vector store's brute force grows linearly: about 2.2 ms per 100k chunks at 4 threads
- 🔁 **Follow-ups:**
  - Install Strawberry Perl and verify the SQLCipher build + overhead; add to CI
  - Shared LRU cache implementation and memory budget; concurrency test with the indexer writing
  - SIMD dot products (AVX2/VNNI) for the vector store
  - Truncation test (designed in via the last-block flag, not yet exercised)
  - Confirm `BitLockerProtection` values on a machine with encryption off
