<#
SP-8: "cheap laptop" performance check on this PC.

Runs every Kairo benchmark inside a Windows Job Object limited to a few slow cores
(E-cores on hybrid Intel CPUs), an optional CPU-rate cap and a memory cap.
Prints ONLY counts and timings (never file names) and saves them to results-*.md.

Usage (PowerShell):
  powershell -ExecutionPolicy Bypass -File D:\Projects\Kairo\spikes\sp8-kit\run-sp8.ps1
  powershell -ExecutionPolicy Bypass -File ...\run-sp8.ps1 -Cores 4 -Rate 70

For a COLD start: restart Windows, open PowerShell, run this before anything else.
#>
param(
  [int]$Cores = 2,
  [int]$Rate = 100,
  [int]$MemGB = 8
)

$ErrorActionPreference = "Continue"
$kit = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $kit "..\..")).Path
$runner = Join-Path $kit "runner\target\release\sp8-runner.exe"
$uptimeMin = [int]((Get-Date) - (Get-CimInstance Win32_OperatingSystem).LastBootUpTime).TotalMinutes
$mode = if ($uptimeMin -le 10) { "cold" } else { "warm" }
$stamp = Get-Date -Format "yyyyMMdd-HHmm"
$out = Join-Path $kit "results-$stamp-$mode-c$Cores-r$Rate.md"
$work = Join-Path $env:TEMP "kairo-sp8-$stamp"
New-Item -ItemType Directory -Force -Path $work | Out-Null

function Write-Out([string]$text) { Write-Host $text; Add-Content -Path $out -Value $text -Encoding UTF8 }

function Invoke-Limited([string]$label, [string[]]$cmd) {
  Write-Out ""
  Write-Out "### $label"
  Write-Out '```'
  $lines = & $runner --cores $Cores --rate $Rate --mem-gb $MemGB --label $label -- @cmd 2>&1
  foreach ($l in $lines) { Write-Out ([string]$l) }
  Write-Out '```'
}

if (-not (Test-Path $runner)) { Write-Host "Runner not built. Run: cargo build --release in $kit\runner"; exit 1 }

$cpu = (Get-CimInstance Win32_Processor).Name
$ramGB = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
$disk = (Get-PhysicalDisk | Select-Object -First 1 | ForEach-Object { "$($_.MediaType) $($_.BusType)" })
Write-Out "# SP-8 results ($mode start, $stamp)"
Write-Out ""
Write-Out "- Host: $cpu, $ramGB GB RAM, disk: $disk"
Write-Out "- Limits: $Cores logical cores (lowest efficiency class first), CPU rate cap $Rate%, memory $MemGB GB"
Write-Out "- Minutes since boot: $uptimeMin ($mode)"

# 1. Discovery (first, so a cold run measures a cold file-system cache)
$core = Join-Path $root "target\release\kairo-core.exe"
if (Test-Path $core) { Invoke-Limited "1. File discovery (kairo-core scan %USERPROFILE%)" @($core, "scan", $env:USERPROFILE) }
else { Write-Out "`n### 1. File discovery: SKIPPED (build with: cargo build --release -p kairo-core)" }

# 2. Encrypted keyword index + vectors + DPAPI
$sp6 = Join-Path $root "spikes\sp6-encryption\target\release\sp6-encryption.exe"
if (Test-Path $sp6) { Invoke-Limited "2. Encrypted keyword index, vectors, key (100k chunks)" @($sp6, (Join-Path $work "sp6"), "100000") }
else { Write-Out "`n### 2. Encryption: SKIPPED (build spikes\sp6-encryption)" }

# 3. Embeddings on CPU (e5-small int8, threads = cores)
$sp2 = Join-Path $root "spikes\sp2-embeddings"
if ((Test-Path (Join-Path $sp2 "models\e5-small")) -and (Get-Command uv -ErrorAction SilentlyContinue)) {
  Push-Location $sp2
  Invoke-Limited "3. Embeddings, e5-small int8 (JSON)" @("uv", "run", "--quiet", "python", "bench.py", "one", "e5-small", "int8", "$Cores")
  Pop-Location
} else { Write-Out "`n### 3. Embeddings: SKIPPED (needs spikes\sp2-embeddings models + uv)" }

# 4. Sandboxed parsing (AppContainer worker)
$sp3 = Join-Path $root "spikes\sp3-sandbox"
$broker = Join-Path $sp3 "target\release\sp3-broker.exe"
if ((Test-Path $broker) -and (Test-Path (Join-Path $sp3 "corpus\normal"))) {
  Invoke-Limited "4. Sandboxed parsing (30 PDF/DOCX, AppContainer)" @($broker, "parse", (Join-Path $sp3 "corpus\normal"), "appcontainer")
} else { Write-Out "`n### 4. Parsing: SKIPPED (build spikes\sp3-sandbox and its corpus)" }

# 5. Local LLM on CPU only (Lite tier: no GPU)
$llama = Join-Path $root "spikes\sp1-llm\vendor\cpu\llama-bench.exe"
$m3 = Join-Path $root "spikes\sp1-llm\models\Llama-3.2-3B-Instruct-Q4_K_M.gguf"
if ((Test-Path $llama) -and (Test-Path $m3)) {
  Invoke-Limited "5. Local 3B model on CPU only" @($llama, "-m", $m3, "-t", "$Cores", "-p", "512", "-n", "32", "-r", "1")
} else { Write-Out "`n### 5. Local LLM: SKIPPED (needs spikes\sp1-llm vendor\cpu + 3B model)" }

Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
Write-Host "`nSaved: $out"
