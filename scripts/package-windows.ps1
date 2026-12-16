param(
    [string]$OutDir = "dist"
)

$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $repoRoot
try {
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
    $stage = Join-Path $OutDir "stage-windows-x64"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Force -Path (Join-Path $stage "catalog") | Out-Null

    Copy-Item -Force "target\release\handcraft.exe" $stage
    Copy-Item -Force "target\release\handcraft-worker-avx2.exe" $stage
    Copy-Item -Force "target\release\handcraft-worker-compat.exe" $stage
    Copy-Item -Force "catalog\models.json" (Join-Path $stage "catalog\models.json")
    Copy-Item -Force "LICENSE" $stage
    Copy-Item -Force "THIRD-PARTY-LICENSES.txt" $stage

    $zipPath = Join-Path $OutDir "Handcraft-windows-x64-portable.zip"
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Compress-Archive -Path "$stage\*" -DestinationPath $zipPath

    $makensis = Get-Command makensis -ErrorAction SilentlyContinue
    if ($makensis) {
        $setupPath = Join-Path $OutDir "Handcraft-windows-x64-setup.exe"
        & makensis.exe "/DSTAGE_DIR=$stage" "/DOUT_FILE=$setupPath" "scripts\windows-installer.nsi"
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } else {
        Write-Warning "makensis not found on PATH; skipped NSIS installer build."
    }
}
finally {
    Pop-Location
}
