$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $repoRoot
try {
    New-Item -ItemType Directory -Force -Path "target\release" | Out-Null

    Write-Host "Building handcraft-worker-avx2.exe (x86-64-v3)..."
    $env:RUSTFLAGS = "-C target-cpu=x86-64-v3"
    cargo build --release -p handcraft-worker --target-dir target\worker-avx2
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Copy-Item -Force "target\worker-avx2\release\handcraft-worker.exe" "target\release\handcraft-worker-avx2.exe"

    Write-Host "Building handcraft-worker-compat.exe (x86-64 baseline)..."
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    cargo build --release -p handcraft-worker --target-dir target\worker-compat
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Copy-Item -Force "target\worker-compat\release\handcraft-worker.exe" "target\release\handcraft-worker-compat.exe"

    Write-Host "Done: target\release\handcraft-worker-avx2.exe and target\release\handcraft-worker-compat.exe"
}
finally {
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    Pop-Location
}
