# Build Kairo's Windows installer (NSIS, per-user, no admin) - README week 10, ADR-0016.
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1
#
# Produces target\release\bundle\nsis\Kairo_<version>_x64-setup.exe with, beside Kairo.exe:
#   kairo-parse-worker.exe   sandboxed document parser
#   pdfium.dll               pinned by SHA-256 (ADR-0006)
#   kairo-llm-worker.exe     local AI engine, only if built by scripts\build-llm.ps1
# Models are NOT bundled: the app downloads them (hash-checked) so the installer stays small.
#
# Optional, from environment variables (never stored in the repo):
#   KAIRO_SIGN_THUMBPRINT     Authenticode certificate thumbprint (Windows cert store) -> signed exe + installer
#   TAURI_SIGNING_PRIVATE_KEY (+ TAURI_SIGNING_PRIVATE_KEY_PASSWORD)  update-signing key -> .sig files
#   KAIRO_UPDATE_PUBKEY, KAIRO_UPDATE_URL   compiled into the app so it can check for signed updates
#   KAIRO_RELEASE_BASE_URL    where the installer will be uploaded; writes latest.json for the update URL
#   KAIRO_LICENSE_PUBKEY      REQUIRED: production licence public key (ADR-0019)
#
# Setup has a licence key page (optional: without a key Kairo offers the 7-day trial, ADR-0028)
# and shows a key's plan features (installer/kairo-pages.nsh, ADR-0021). A release build also
# writes KairoSetup.exe, the name the website's Download button fetches from the latest GitHub
# release (apps/web/README.md). -DevLicenseKey builds a TEST installer that trusts the
# development licence key (config/license_pubkey.dev.txt); it is renamed *-DEV-KEY-setup.exe
# and must never be shipped.
param([switch]$NoSqlcipher, [switch]$DevLicenseKey)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$rel = Join-Path $root 'target\release'
$appDir = Join-Path $root 'apps\desktop\src-tauri'
$PdfiumSha = 'b9324fe77556753e24443b8ff1d03b39a3aa01ccd6e56e7debb82922438e8965'

function Get-Sha([string]$path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant() }

if (-not (Get-Command cargo-tauri -ErrorAction SilentlyContinue)) {
  throw "Tauri CLI missing. Install once: cargo install tauri-cli --version =2.12.6 --locked"
}
if (-not $NoSqlcipher) {
  # SQLCipher (encrypted database) needs Perl to build its vendored OpenSSL (manual_steps 2b).
  if (Test-Path 'C:\Strawberry\perl\bin\perl.exe') { $env:PATH = "C:\Strawberry\perl\bin;$env:PATH" }
  elseif (-not (Get-Command perl -ErrorAction SilentlyContinue)) { throw "Strawberry Perl is needed for the encrypted database (or pass -NoSqlcipher for a test build)." }
}

# Licence keys (ADR-0019): a release must trust the production licence public key, or every
# installation stays locked. Never the development key in config/.
$devKey = (Get-Content (Join-Path $root 'config\license_pubkey.dev.txt') -Raw).Trim()
if ($DevLicenseKey) {
  $env:KAIRO_LICENSE_PUBKEY = $devKey
  Write-Warning "TEST installer: trusts the development licence key. Never ship it."
} else {
  if (-not $env:KAIRO_LICENSE_PUBKEY) {
    throw "KAIRO_LICENSE_PUBKEY is not set (manual_steps step 27: kairo-license keygen, then set it to license-signing.pub)."
  }
  if ($env:KAIRO_LICENSE_PUBKEY.Trim() -eq $devKey) { throw "KAIRO_LICENSE_PUBKEY is the development key; use your production key." }
}

Push-Location $root
try {
  Write-Host "1/4 Building the sandboxed parser (release)..."
  cargo build --release -p kairo-parse --bin kairo-parse-worker
  if ($LASTEXITCODE -ne 0) { throw "parser build failed" }

  Write-Host "2/4 Checking pdfium.dll (pinned SHA-256)..."
  $pdfium = Join-Path $rel 'pdfium.dll'
  if (-not (Test-Path $pdfium) -or (Get-Sha $pdfium) -ne $PdfiumSha) {
    $candidate = Join-Path $root 'target\debug\pdfium.dll'
    if ((Test-Path $candidate) -and (Get-Sha $candidate) -eq $PdfiumSha) {
      Copy-Item $candidate $pdfium -Force
    } else {
      throw "pdfium.dll with SHA-256 $PdfiumSha not found. Put the pdfium-binaries v160.0.8179.0 win-x64 DLL in target\release (ADR-0006)."
    }
  }

  $resources = [ordered]@{
    ((Join-Path $rel 'kairo-parse-worker.exe') -replace '\\', '/') = 'kairo-parse-worker.exe'
    ($pdfium -replace '\\', '/') = 'pdfium.dll'
  }
  $llm = Join-Path $rel 'kairo-llm-worker.exe'
  if (Test-Path $llm) {
    $resources[($llm -replace '\\', '/')] = 'kairo-llm-worker.exe'
    Write-Host "    including the local AI engine ($llm)"
  } else {
    Write-Warning "No local AI engine (target\release\kairo-llm-worker.exe). Build it with scripts\build-llm.ps1 to include it; search and Cloud AI work without it."
  }

  $windows = [ordered]@{
    nsis = [ordered]@{
      installMode = 'currentUser'
      displayLanguageSelector = $false
      # Licence key and plan features pages (ADR-0021).
      template = ((Join-Path $appDir 'installer\installer.nsi') -replace '\\', '/')
      installerHooks = ((Join-Path $appDir 'installer\kairo-pages.nsh') -replace '\\', '/')
    }
    webviewInstallMode = [ordered]@{ type = 'downloadBootstrapper' }
  }
  if ($env:KAIRO_SIGN_THUMBPRINT) {
    $windows.certificateThumbprint = $env:KAIRO_SIGN_THUMBPRINT
    $windows.digestAlgorithm = 'sha256'
    $windows.timestampUrl = 'http://timestamp.digicert.com'
    Write-Host "    Authenticode signing with certificate $($env:KAIRO_SIGN_THUMBPRINT)"
  } else {
    Write-Warning "Not code-signed (set KAIRO_SIGN_THUMBPRINT; manual_steps step 7). Windows SmartScreen will warn testers."
  }
  $bundle = [ordered]@{
    active = $true
    targets = @('nsis')
    publisher = 'Kairo'
    category = 'Productivity'
    shortDescription = 'Private search and cited answers over your own files'
    resources = $resources
    windows = $windows
  }
  $plugins = $null
  if ($env:TAURI_SIGNING_PRIVATE_KEY) {
    # The bundler signs only when it also knows the matching public key (the one compiled
    # into the app via KAIRO_UPDATE_PUBKEY), so a release can't be signed with a stray key.
    if (-not $env:KAIRO_UPDATE_PUBKEY) { throw "TAURI_SIGNING_PRIVATE_KEY is set but KAIRO_UPDATE_PUBKEY is not (manual_steps step 26)." }
    $bundle.createUpdaterArtifacts = $true
    $updater = [ordered]@{ pubkey = $env:KAIRO_UPDATE_PUBKEY.Trim() }
    if ($env:KAIRO_UPDATE_URL) { $updater.endpoints = @($env:KAIRO_UPDATE_URL) }
    $plugins = [ordered]@{ updater = $updater }
    Write-Host "    update signature (.sig) will be created"
  }
  if (-not $env:KAIRO_UPDATE_PUBKEY -or -not $env:KAIRO_UPDATE_URL) {
    Write-Warning "KAIRO_UPDATE_PUBKEY / KAIRO_UPDATE_URL not set: this build cannot check for updates."
  }
  # Usage reports (ADR-0022): compiled in from these; without them the build sends none.
  if (-not $env:KAIRO_TELEMETRY_URL -or -not $env:KAIRO_TELEMETRY_KEY) {
    Write-Warning "KAIRO_TELEMETRY_URL / KAIRO_TELEMETRY_KEY not set: this build sends no usage reports (manual_steps step 28)."
  } elseif (-not $env:KAIRO_TELEMETRY_URL.StartsWith('https://')) {
    throw "KAIRO_TELEMETRY_URL must start with https://"
  }
  $configPath = Join-Path $root 'target\tauri.bundle.json'
  $config = [ordered]@{ bundle = $bundle }
  if ($plugins) { $config.plugins = $plugins }
  $json = ($config | ConvertTo-Json -Depth 6)
  [IO.File]::WriteAllText($configPath, $json, (New-Object Text.UTF8Encoding($false)))

  Write-Host "3/4 Building Kairo (release) and the installer..."
  Push-Location $appDir
  try {
    if ($NoSqlcipher) { cargo tauri build --config $configPath }
    else { cargo tauri build --config $configPath --features sqlcipher }
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed" }
  } finally { Pop-Location }

  Write-Host "4/4 Result"
  $setup = Get-ChildItem (Join-Path $rel 'bundle\nsis') -Filter '*-setup.exe' | Where-Object { $_.Name -notlike '*-DEV-KEY-*' } | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  if (-not $setup) { throw "installer not found" }
  if ($DevLicenseKey) {
    $devPath = Join-Path $setup.DirectoryName ($setup.Name -replace '-setup\.exe$', '-DEV-KEY-setup.exe')
    Move-Item -Force $setup.FullName $devPath
    $setup = Get-Item $devPath
  }
  $mb = [math]::Round($setup.Length / 1MB, 1)
  Write-Host ("    {0}  {1} MB  sha256 {2}" -f $setup.FullName, $mb, (Get-Sha $setup.FullName))
  if ($mb -gt 50) { Write-Warning "Installer is over the 50 MB budget (README perf budgets)." }
  if (-not $DevLicenseKey) {
    $web = Join-Path $setup.DirectoryName 'KairoSetup.exe'
    Copy-Item -Force $setup.FullName $web
    Write-Host "    website download: attach this file to the GitHub release: $web"
  }

  $sig = "$($setup.FullName).sig"
  if ((Test-Path $sig) -and $env:KAIRO_RELEASE_BASE_URL) {
    $version = (Get-Content (Join-Path $appDir 'tauri.conf.json') -Raw | ConvertFrom-Json).version
    $manifest = [ordered]@{
      version = $version
      notes = ''
      pub_date = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
      platforms = [ordered]@{
        'windows-x86_64' = [ordered]@{
          signature = (Get-Content $sig -Raw).Trim()
          url = ($env:KAIRO_RELEASE_BASE_URL.TrimEnd('/') + '/' + $setup.Name)
        }
      }
    }
    $latest = Join-Path $setup.DirectoryName 'latest.json'
    [IO.File]::WriteAllText($latest, ($manifest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))
    Write-Host "    update manifest: $latest (upload it with the installer)"
  }
} finally { Pop-Location }
