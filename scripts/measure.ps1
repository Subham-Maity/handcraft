<#
.SYNOPSIS
Phase 0/1 benchmark and memory measurement runner (T0.6, T1.13 / B1).
#>
param(
    [ValidateSet("bench", "idle")]
    [string]$Mode = "bench",
    [string]$ModelsDir = "E:\models",
    [int]$LeaveFreeMb = 1400,
    [string]$AffinityMask = "0xF",
    [string]$AppExe = ".\target\release\handcraft.exe",
    [string]$DataDir = ""
)

$ErrorActionPreference = "Stop"

if ($Mode -eq "idle") {
    if (-not (Test-Path $AppExe)) {
        Write-Error "App executable not found at $AppExe. Build with: cargo build --release -p handcraft"
        exit 1
    }

    $argList = @("--tray")
    if ($DataDir -ne "") {
        $argList += @("--data-dir", $DataDir)
    }

    Write-Host "=== Idle Memory Measurement (B1) ==="
    $proc = Start-Process -FilePath $AppExe -ArgumentList $argList -PassThru
    try {
        Start-Sleep -Seconds 5
        $proc.Refresh()
        if ($proc.HasExited) {
            Write-Error "handcraft.exe exited prematurely with code $($proc.ExitCode)"
            exit 1
        }
        $wsMb = [math]::Round($proc.WorkingSet64 / 1MB, 2)
        $privMb = [math]::Round($proc.PrivateMemorySize64 / 1MB, 2)
        Write-Host "PID: $($proc.Id)"
        Write-Host "WorkingSet: $wsMb MB ($($proc.WorkingSet64) bytes)"
        Write-Host "PrivateBytes: $privMb MB ($($proc.PrivateMemorySize64) bytes)"
    } finally {
        Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
    }
    exit 0
}

Write-Host "=== Memory Bandwidth ==="
& ".\target\release\hc-membench.exe"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$hog = Start-Process -FilePath ".\target\release\hc-hog.exe" -ArgumentList "--leave-free-mb", "$LeaveFreeMb" -PassThru -NoNewWindow
Start-Sleep -Seconds 3

try {
    $candidates = @(
        @{ id = "qwen3.5-0.8b-q4km"; file = "Qwen3.5-0.8B-Q4_K_M.gguf"; fmt = "qwen35_chatml" },
        @{ id = "lfm2.5-350m-q4km"; file = "LFM2.5-350M-Q4_K_M.gguf"; fmt = "lfm2_chatml" },
        @{ id = "smollm2-360m-q4km"; file = "SmolLM2-360M-Instruct-Q4_K_M.gguf"; fmt = "chatml_plain" },
        @{ id = "qwen3-0.6b-q4km"; file = "Qwen3-0.6B-Q4_K_M.gguf"; fmt = "qwen35_chatml" },
        @{ id = "lfm2-700m-q4km"; file = "LFM2-700M-Q4_K_M.gguf"; fmt = "lfm2_chatml" },
        @{ id = "lfm2.5-1.2b-instruct-q4km"; file = "LFM2.5-1.2B-Instruct-Q4_K_M.gguf"; fmt = "lfm2_chatml" },
        @{ id = "qwen3.5-2b-q4km"; file = "Qwen3.5-2B-Q4_K_M.gguf"; fmt = "qwen35_chatml" }
    )

    Write-Host "`n=== Model Benchmarks (dev-sim: leave_free_mb=$LeaveFreeMb, affinity=$AffinityMask) ==="
    foreach ($c in $candidates) {
        $path = Join-Path $ModelsDir $c.file
        if (Test-Path $path) {
            & ".\target\release\hc-bench.exe" model --model $path --format $c.fmt --threads 2 --threads-batch 4 --affinity-mask $AffinityMask --hog-pid $hog.Id
        }
    }
} finally {
    Stop-Process -Id $hog.Id -Force -ErrorAction SilentlyContinue
}
