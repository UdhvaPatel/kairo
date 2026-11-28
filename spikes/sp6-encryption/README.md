# SP-6 spike: encryption at rest

Throwaway prototype. **Result and decision: [ADR-0009](../../docs/adr/0009-encryption-at-rest.md).** Raw output: [results_raw.md](results_raw.md).

- `src/encdir.rs`: encrypted Tantivy `Directory` (XChaCha20-Poly1305 blocks, lazy or full decryption)
- `src/main.rs`: benchmark (plain vs encrypted search, entropy, tamper, wrong key, vector brute force, DPAPI)
- `sqlcipher-check/`: SQLCipher build + overhead check (needs Strawberry Perl on Windows)

```bash
cd spikes/sp6-encryption
cargo build --release
./target/release/sp6-encryption.exe <scratch_dir> 100000
```
