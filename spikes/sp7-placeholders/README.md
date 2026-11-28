# SP-7 spike: OneDrive "files on demand" detection

Throwaway prototype. **Result and decision: [ADR-0010](../../docs/adr/0010-cloud-placeholder-detection.md).**

Setup: a OneDrive folder `KairoTest` with `folder_00..folder_09`, 100 small files each, made online-only with **Free up space**.

```bash
cd spikes/sp7-placeholders
cargo build --release
./target/release/sp7-placeholders.exe "$USERPROFILE/OneDrive/KairoTest"
```
Steps 4–6 intentionally download a few files (13–16 total) to prove which operations trigger downloads. Run **Free up space** on the folder again to reset before re-running.
