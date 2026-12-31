param(
    [switch]$Build,
    [switch]$SkipBuild,
    [ValidateSet("balanced", "aggressive", "passthrough")]
    [string]$Profile,
    [switch]$NoPath,
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"

$RepoSlug = "lucasmrthomaz/EcoLLM"
$ReleaseAssetUrl = "https://github.com/$RepoSlug/releases/latest/download/ecollm-windows-x64.exe"
$RepoRoot = if ($PSScriptRoot) { Split-Path -Parent $PSScriptRoot } else { $null }

$ExeRelease = if ($RepoRoot) { Join-Path $RepoRoot "target\release\ecollm.exe" } else { $null }
$ExePrebuilt = if ($RepoRoot) { Join-Path $RepoRoot "dist\ecollm.exe" } else { $null }
$ExeInstalled = Join-Path $env:USERPROFILE ".gemini\config\plugins\ecollm\bin\ecollm.exe"
$TempExe = $null

function Invoke-CargoBuild {
    param([string]$RootDir)
    if (-not $RootDir -or -not (Test-Path (Join-Path $RootDir "Cargo.toml"))) {
        throw "Source repository not found. Run from a cloned repository or install without -Build."
    }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw "Rust/Cargo is not installed. Install Rust from https://rustup.rs or run without -Build to use the prebuilt binary."
    }
    Write-Host "Building EcoLLM release binary with cargo..."
    Push-Location $RootDir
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

try {
    $ExeToRun = $null

    if ($Uninstall) {
        if ($ExeInstalled -and (Test-Path $ExeInstalled)) {
            $ExeToRun = $ExeInstalled
        } elseif ($ExePrebuilt -and (Test-Path $ExePrebuilt)) {
            $ExeToRun = $ExePrebuilt
        } elseif ($ExeRelease -and (Test-Path $ExeRelease)) {
            $ExeToRun = $ExeRelease
        }
    } elseif ($Build -and -not $SkipBuild) {
        Invoke-CargoBuild -RootDir $RepoRoot
        if (Test-Path $ExeRelease) { $ExeToRun = $ExeRelease }
    } else {
        # Smart Auto:
        # 1. Local target\release\ecollm.exe (if already built)
        # 2. Local prebuilt dist\ecollm.exe (works from ZIP / git clone without Rust)
        # 3. Download latest GitHub Release asset (works for 1-liner `irm ... | iex`)
        # 4. Fallback to cargo build --release if in repo and Rust is installed
        if ($ExeRelease -and (Test-Path $ExeRelease)) {
            Write-Host "Using local release binary: $ExeRelease"
            $ExeToRun = $ExeRelease
        } elseif ($ExePrebuilt -and (Test-Path $ExePrebuilt)) {
            Write-Host "Using bundled prebuilt binary: $ExePrebuilt"
            $ExeToRun = $ExePrebuilt
        } else {
            $TempExe = Join-Path ([System.IO.Path]::GetTempPath()) ("ecollm-install-" + [guid]::NewGuid().ToString("N").Substring(0, 8) + ".exe")
            Write-Host "Downloading latest EcoLLM Windows binary from GitHub Releases..."
            try {
                Invoke-WebRequest -Uri $ReleaseAssetUrl -OutFile $TempExe -UseBasicParsing
                if ((Test-Path $TempExe) -and ((Get-Item $TempExe).Length -gt 0)) {
                    $ExeToRun = $TempExe
                }
            } catch {
                Write-Warning "Could not download GitHub Release binary: $($_.Exception.Message)"
                if (Test-Path $TempExe) { Remove-Item -Force $TempExe -ErrorAction SilentlyContinue }
                $TempExe = $null
            }

            if (-not $ExeToRun -and $RepoRoot -and (Test-Path (Join-Path $RepoRoot "Cargo.toml")) -and (Get-Command cargo -ErrorAction SilentlyContinue)) {
                Invoke-CargoBuild -RootDir $RepoRoot
                if (Test-Path $ExeRelease) { $ExeToRun = $ExeRelease }
            }
        }
    }

    if (-not $ExeToRun) {
        throw "EcoLLM binary not found. Download the repository ZIP (which includes dist\ecollm.exe), wait for a GitHub Release, or install Rust from https://rustup.rs."
    }

    $InitArgs = @("init")
    if ($Profile) { $InitArgs += @("--profile", $Profile) }
    if ($NoPath) { $InitArgs += "--no-path" }
    if ($Uninstall) { $InitArgs += "--uninstall" }

    & $ExeToRun @InitArgs
    if ($LASTEXITCODE -ne 0) {
        throw "ecollm init failed with exit code $LASTEXITCODE"
    }

    if (-not $Uninstall) {
        Write-Host ""
        Write-Host "Next steps:" -ForegroundColor Green
        Write-Host "  1. Open a NEW terminal so PATH changes take effect, then run: ecollm doctor --e2e"
        Write-Host "  2. In Antigravity IDE, press Ctrl+Shift+P and run 'Developer: Reload Window' to load the status bar extension."
    }
}
finally {
    if ($TempExe -and (Test-Path $TempExe)) {
        Remove-Item -Force $TempExe -ErrorAction SilentlyContinue
    }
}
