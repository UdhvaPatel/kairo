# SP-3 spike: sandboxed document parser (Windows)

Throwaway prototype. **Result and decision: [ADR-0006](../../docs/adr/0006-parser-sandbox.md).**

## Reproduce
```bash
cd spikes/sp3-sandbox
cargo build --release

# PDFium (prebuilt, into its own folder). Check the sha256 against ADR-0006.
mkdir -p vendor/pdfium && cd vendor/pdfium
curl -sSL -o pdfium-win-x64.tgz https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-win-x64.tgz
tar -xzf pdfium-win-x64.tgz && sha256sum bin/pdfium.dll && cd ../..
cp vendor/pdfium/bin/pdfium.dll target/release/

./target/release/sp3-corpus.exe corpus                          # normal + malicious test files
./target/release/sp3-broker.exe probe                           # containment matrix
./target/release/sp3-broker.exe parse corpus/normal appcontainer
./target/release/sp3-broker.exe parse corpus/normal appcontainer --fresh
./target/release/sp3-broker.exe parse corpus/malicious appcontainer
```
`probe` makes one outbound TCP connection attempt to `1.1.1.1:443` (no data sent) to check network blocking, and opens a temporary test-only listener on `127.0.0.1`.

The broker grants the AppContainer SID read+execute on `sp3-worker.exe` and `pdfium.dll` (via `icacls`). The AppContainer profile `Kairo.Spike3.ParseWorker` stays registered after the spike. It is harmless; the real installer/uninstaller will create and delete Kairo's profile (`DeleteAppContainerProfile`).
