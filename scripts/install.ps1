param(
    [switch]$SkipBuild,
    [ValidateSet("balanced", "aggressive", "passthrough")]
    [string]$Profile,
    [switch]$NoPath,
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$ExeRelease = Join-Path $RepoRoot "target\release\ecollm.exe"
$ExeInstalled = Join-Path $env:USERPROFILE ".gemini\config\plugins\ecollm\bin\ecollm.exe"

if (-not $SkipBuild -and -not $Uninstall) {
    Write-Host "Building EcoLLM release binary..."
    Push-Location $RepoRoot
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
    }
}

$ExeToRun = if (Test-Path $ExeRelease) { $ExeRelease } elseif (Test-Path $ExeInstalled) { $ExeInstalled } else { throw "EcoLLM binary not found. Run without -SkipBuild first." }

$InitArgs = @("init")
if ($Profile) { $InitArgs += @("--profile", $Profile) }
if ($NoPath) { $InitArgs += "--no-path" }
if ($Uninstall) { $InitArgs += "--uninstall" }

& $ExeToRun @InitArgs
if ($LASTEXITCODE -ne 0) {
    throw "ecollm init failed with exit code $LASTEXITCODE"
}
