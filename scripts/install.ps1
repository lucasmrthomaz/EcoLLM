param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$PluginSrc = Join-Path $RepoRoot "plugin"
$TargetDir = Join-Path $env:USERPROFILE ".gemini\config\plugins\ecollm"
$BinDir = Join-Path $TargetDir "bin"

if (-not $SkipBuild) {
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

$ExeSrc = Join-Path $RepoRoot "target\release\ecollm.exe"
if (-not (Test-Path $ExeSrc)) {
    throw "Compiled binary not found at $ExeSrc"
}

Write-Host "Installing EcoLLM plugin to $TargetDir..."
New-Item -ItemType Directory -Force -Path $TargetDir | Out-Null
New-Item -ItemType Directory -Force -Path $BinDir | Out-Null

Copy-Item -Path (Join-Path $PluginSrc "plugin.json") -Destination (Join-Path $TargetDir "plugin.json") -Force
Copy-Item -Path (Join-Path $PluginSrc "assets") -Destination $TargetDir -Recurse -Force
Copy-Item -Path (Join-Path $PluginSrc "rules") -Destination $TargetDir -Recurse -Force
Copy-Item -Path (Join-Path $PluginSrc "skills") -Destination $TargetDir -Recurse -Force
Copy-Item -Path $ExeSrc -Destination (Join-Path $BinDir "ecollm.exe") -Force

$HooksJson = @'
{
  "ecollm-compressor": {
    "PreToolUse": [
      {
        "matcher": "run_command",
        "hooks": [
          {
            "type": "command",
            "command": "bin\\ecollm.exe hook pre-tool",
            "timeout": 10
          }
        ]
      }
    ],
    "PreInvocation": [
      {
        "type": "command",
        "command": "bin\\ecollm.exe hook pre-invocation",
        "timeout": 5
      }
    ]
  }
}
'@
Set-Content -Path (Join-Path $TargetDir "hooks.json") -Value $HooksJson -Encoding UTF8

# Ensure $BinDir is in Windows User PATH idempotently
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$PathEntries = if ($UserPath) { $UserPath -split ";" | Where-Object { $_ -ne "" } } else { @() }
$NormalizedBin = $BinDir.TrimEnd('\')
$AlreadyInPath = $PathEntries | Where-Object { $_.TrimEnd('\') -ieq $NormalizedBin }
if (-not $AlreadyInPath) {
    $NewPath = if ($UserPath) { "$UserPath;$BinDir" } else { $BinDir }
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    Write-Host "Added $BinDir to User PATH."
} else {
    Write-Host "$BinDir is already in User PATH."
}

Write-Host "Running EcoLLM doctor..."
& (Join-Path $BinDir "ecollm.exe") doctor
if ($LASTEXITCODE -ne 0) {
    throw "ecollm doctor failed"
}

Write-Host "EcoLLM plugin installed successfully."
