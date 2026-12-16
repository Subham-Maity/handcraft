$ErrorActionPreference = "Stop"

$forbidden = @("reqwest", "hyper", "ureq", "isahc", "surf", "attohttpc")
$crates = @("handcraft", "handcraft-core", "handcraft-os", "handcraft-worker")

foreach ($crate in $crates) {
    $tree = cargo tree -e normal -p $crate | Out-String
    if ($LASTEXITCODE -ne 0) {
        Write-Error "cargo tree failed for $crate"
        exit 1
    }
    foreach ($dep in $forbidden) {
        if ($tree -match "\b$dep\b") {
            Write-Error "Forbidden HTTP crate '$dep' found in dependency tree of $crate"
            exit 1
        }
    }
}

Write-Host "OK: no forbidden HTTP crates in shipped dependency trees."
