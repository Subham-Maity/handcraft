# Fails unless the tag, the workspace version and the changelog agree.
param([Parameter(Mandatory = $true)][string]$Tag)

$ErrorActionPreference = "Stop"
$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Push-Location $repoRoot
try {
    $want = $Tag.TrimStart("v")
    $cargo = (Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    if ($cargo -ne $want) { throw "Tag $Tag does not match the workspace version $cargo." }
    $log = Get-Content "CHANGELOG.md" -Raw
    if ($log -notmatch "(?m)^## \[$([regex]::Escape($want))\]") { throw "CHANGELOG.md has no entry for $want." }
    Write-Host "Version $want is consistent."
}
finally {
    Pop-Location
}
