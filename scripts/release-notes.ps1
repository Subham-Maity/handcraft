# Writes the CHANGELOG.md section for a version to a file (used as the release notes).
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$OutFile
)

$ErrorActionPreference = "Stop"
$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$lines = Get-Content (Join-Path $repoRoot "CHANGELOG.md")
$v = $Version.TrimStart("v")
$start = -1
for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -match "^## \[$([regex]::Escape($v))\]") { $start = $i + 1; break }
}
if ($start -lt 0) { throw "No CHANGELOG.md entry for $v." }
$end = $lines.Count
for ($i = $start; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -match "^## \[") { $end = $i; break }
}
$body = ($lines[$start..($end - 1)] -join "`n").Trim()
if (-not $body) { throw "The CHANGELOG.md entry for $v is empty." }
Set-Content -Path $OutFile -Value $body -Encoding utf8
Write-Host "Wrote release notes for $v to $OutFile"
