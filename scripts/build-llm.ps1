# Build the sandboxed local-AI worker (kairo-llm-worker.exe) with llama.cpp.
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-llm.ps1          # GPU (Vulkan) if the SDK is installed, else CPU
#   powershell -ExecutionPolicy Bypass -File scripts\build-llm.ps1 -Cpu     # force CPU-only
#
# Needs: CMake, LLVM (libclang, for Rust bindings), MSVC Build Tools; Vulkan SDK for GPU.
# See manual_steps.md step 21. Output: target\release\kairo-llm-worker.exe
param([switch]$Cpu)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)

function Find-Tool($name, $candidates) {
    $cmd = Get-Command $name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    foreach ($c in $candidates) { if (Test-Path $c) { return $c } }
    return $null
}

$cmake = if ($env:CMAKE) { $env:CMAKE } else { Find-Tool "cmake" @("$env:ProgramFiles\CMake\bin\cmake.exe") }
if (-not $cmake) { throw "CMake not found. Install it (manual_steps.md step 21): winget install Kitware.CMake" }
$env:CMAKE = $cmake

if (-not $env:LIBCLANG_PATH) {
    $clang = @("$env:ProgramFiles\LLVM\bin\libclang.dll") | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $clang) { throw "libclang not found. Install LLVM (manual_steps.md step 21): winget install LLVM.LLVM" }
    $env:LIBCLANG_PATH = Split-Path $clang
}

# The cmake crate can mis-detect new Visual Studio versions; pick the generator explicitly.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not $env:CMAKE_GENERATOR -and (Test-Path $vswhere)) {
    $major = (& $vswhere -latest -products * -property installationVersion).Split(".")[0]
    $gen = @{ "18" = "Visual Studio 18 2026"; "17" = "Visual Studio 17 2022"; "16" = "Visual Studio 16 2019" }[$major]
    if ($gen) { $env:CMAKE_GENERATOR = $gen }
}

$features = "engine"
if (-not $Cpu -and $env:VULKAN_SDK) { $features = "vulkan" }
elseif (-not $Cpu) { Write-Host "Vulkan SDK not found: building CPU-only (install it for GPU speed, step 21)." }

Write-Host "CMake: $cmake`nlibclang: $env:LIBCLANG_PATH`nGenerator: $env:CMAKE_GENERATOR`nFeatures: $features"
Write-Host "First build compiles llama.cpp (5-15 minutes)..."
cargo build -p kairo-llm --features $features --release
if ($LASTEXITCODE -ne 0) { throw "build failed" }
Write-Host "Done: target\release\kairo-llm-worker.exe ($features)"
