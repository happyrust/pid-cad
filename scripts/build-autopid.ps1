<#
.SYNOPSIS
    Build and publish the single canonical AutoPID desktop executable to ..\AutoPID-latest\autopid.exe.
#>
[CmdletBinding()]
param(
    [switch]$Offline,
    [switch]$NoBuild,
    [string]$SourceExe = "",
    [switch]$Launch
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$WorkspaceRoot = Split-Path $RepoRoot -Parent
$OutDir = Join-Path $WorkspaceRoot "AutoPID-latest"
$TargetExe = Join-Path $OutDir "autopid.exe"
$TmpExe = Join-Path $OutDir "autopid.exe.tmp"
$VersionFile = Join-Path $OutDir "version.txt"

if (-not $NoBuild) {
    $savedTargetDir = $env:CARGO_TARGET_DIR
    Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    try {
        $cargoArgs = @("build", "--manifest-path", (Join-Path $RepoRoot "Cargo.toml"), "--release", "--bin", "autopid")
        if ($Offline) {
            $cargoArgs = @("build", "--offline", "--manifest-path", (Join-Path $RepoRoot "Cargo.toml"), "--release", "--bin", "autopid")
        }
        Write-Host "[AutoPID] Building release binary (standard target/release)..."
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        if ($null -ne $savedTargetDir -and $savedTargetDir -ne "") {
            $env:CARGO_TARGET_DIR = $savedTargetDir
        }
    }
}

if ([string]::IsNullOrWhiteSpace($SourceExe)) {
    $SourceExe = Join-Path $RepoRoot "target\release\autopid.exe"
}
if (-not (Test-Path -LiteralPath $SourceExe -PathType Leaf)) {
    throw "Source executable not found: $SourceExe"
}

$srcItem = Get-Item -LiteralPath $SourceExe
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

try {
    Copy-Item -LiteralPath $srcItem.FullName -Destination $TmpExe -Force
    Move-Item -LiteralPath $TmpExe -Destination $TargetExe -Force
}
catch {
    Remove-Item -LiteralPath $TmpExe -Force -ErrorAction SilentlyContinue
    throw "Failed to update $TargetExe (is AutoPID currently open? Close autopid.exe and retry). Error: $_"
}

$branch = (& git -C $RepoRoot rev-parse --abbrev-ref HEAD 2>$null)
if (-not $branch) { $branch = "unknown" }
$commit = (& git -C $RepoRoot rev-parse --short HEAD 2>$null)
if (-not $commit) { $commit = "unknown" }
$dirty = (& git -C $RepoRoot status --porcelain 2>$null)
$dirtyFlag = if ($dirty) { "yes (contains uncommitted workspace changes)" } else { "no (clean HEAD)" }

$dstItem = Get-Item -LiteralPath $TargetExe
$sizeMb = [math]::Round($dstItem.Length / 1MB, 1)
$versionLines = @(
    "Product: AutoPID v0.1.0"
    "Executable: $($dstItem.FullName)"
    "SizeMB: $sizeMb MB ($($dstItem.Length) bytes)"
    "SourceBuiltAt: $($srcItem.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss'))"
    "PublishedAt: $((Get-Date).ToString('yyyy-MM-dd HH:mm:ss'))"
    "SourcePath: $($srcItem.FullName)"
    "GitBranch: $branch"
    "GitCommit: $commit"
    "WorkingTreeDirty: $dirtyFlag"
)
[System.IO.File]::WriteAllLines($VersionFile, $versionLines, [System.Text.UTF8Encoding]::new($false))

Write-Host "[AutoPID] Updated canonical binary: $TargetExe ($sizeMb MB)"
Write-Host "[AutoPID] Updated metadata: $VersionFile"

if ($Launch) {
    Start-Process -FilePath $TargetExe
}
