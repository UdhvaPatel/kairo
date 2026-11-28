Corpus: 100000 chunks × 60 words (41.8 MB text), 300 two-term queries

| Index | Build s | Size MB | Open ms | Search p50 ms | Search p95 ms | Overhead p50 |
|---|---|---|---|---|---|---|
| plain (mmap) | 0.3 | 12.0 | 5.7 | 0.052 | 0.097 | baseline |
| encrypted 4K blocks, lazy, no cache | 0.4 | 12.0 | 6.5 | 0.335 | 0.400 | +547% |
| encrypted 4K blocks, lazy, 256-block cache | 0.4 | 12.0 | 1.6 | 0.076 | 0.156 | +46% |
| encrypted 4K blocks, full decrypt to RAM | 0.4 | 12.0 | 26.7 | 0.045 | 0.101 | -13% |
| encrypted 16K blocks, lazy, no cache | 0.4 | 12.0 | 12.4 | 0.379 | 0.468 | +632% |
| encrypted 16K blocks, lazy, 256-block cache | 0.4 | 12.0 | 2.0 | 0.058 | 0.148 | +12% |
| encrypted 16K blocks, full decrypt to RAM | 0.4 | 12.0 | 22.5 | 0.049 | 0.102 | -5% |
| encrypted 64K blocks, lazy, no cache | 0.4 | 12.0 | 9.6 | 0.668 | 0.806 | +1191% |
| encrypted 64K blocks, lazy, 256-block cache | 0.4 | 12.0 | 2.6 | 0.055 | 0.111 | +6% |
| encrypted 64K blocks, full decrypt to RAM | 0.4 | 12.0 | 20.2 | 0.043 | 0.082 | -17% |

Plaintext check: the raw-substring test was invalid (Tantivy compresses terms, so even the plain
index showed 0 hits). Replaced by entropy/compressibility (measured with Python on the same files):
  plain   12.0 MB  entropy 7.1069 bits/byte  zlib ratio 77.3%
  enc4K   12.0 MB  entropy 8.0000 bits/byte  zlib ratio 100.0%
  enc16K  12.0 MB  entropy 8.0000 bits/byte  zlib ratio 100.0%
  enc64K  12.0 MB  entropy 8.0000 bits/byte  zlib ratio 100.0%
  vectors_100000.kenc: zlib ratio 100.0%
Tamper test (1 bit flipped in largest segment file): REJECTED ✅ (Failed to open file for read: 'IoError { io_error: Custom { kind: InvalidData, error: "dec)
Wrong key: REJECTED ✅

| Vectors (384-dim int8) | File MB | Load+decrypt ms | Search 1 thread p50 ms | Search 4 threads p50 ms |
|---|---|---|---|---|
| 100000 | 38 | 53 | 7.3 | 2.5 |
| 500000 | 192 | 234 | 38.6 | 11.3 |

DPAPI key wrapping (current user):
  32-byte key → 262-byte wrapped blob | protect 1.69 ms | unprotect 0.21 ms
  round trip matches: true
  raw key bytes appear in wrapped blob: false
  tampered blob rejected: true
