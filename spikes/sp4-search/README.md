# SP-4 spike: Windows Search index vs parallel directory walk

Throwaway prototype. **Result and decision: [ADR-0007](../../docs/adr/0007-file-discovery-bootstrap.md).**

Prints only counts, timings and extension histograms, never file names.

```bash
cd spikes/sp4-search
cargo build --release
./target/release/sp4-search.exe compare "$USERPROFILE"   # index vs walk + coverage
./target/release/sp4-search.exe walk 'D:\Projects'
SP4_THREADS=8 ./target/release/sp4-search.exe walk "$USERPROFILE"
```
