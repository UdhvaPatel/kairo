# SP-5 spike: core daemon + user-only named pipe

Throwaway prototype. **Result and decision: [ADR-0008](../../docs/adr/0008-core-process-model-ipc.md).**

## Reproduce (Windows)
```powershell
cd spikes\sp5-ipc
cargo build --release
# terminal 1
.\target\release\sp5-daemon.exe
# terminal 2
.\target\release\sp5-client.exe status      # shows background "indexing" counter
.\target\release\sp5-client.exe bench 20000 # latency percentiles
.\target\release\sp5-client.exe status      # counter advanced between clients
.\target\release\sp5-client.exe bad-token   # expect PASS
.\target\release\sp5-client.exe squat       # expect PASS
.\target\release\sp5-client.exe flood       # expect PASS
```
Check sockets and permissions:
```powershell
$p = (Get-Process sp5-daemon).Id
Get-NetTCPConnection -OwningProcess $p      # expect nothing
(Get-Acl "$env:LOCALAPPDATA\Kairo\spike5").Access
```
