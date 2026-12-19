# Reproduce the private #257 inventory from the same test executable and frozen split.
# 0 = no duplicate observed, 3 = unresolved groups, 2 = invalid evidence or test failure.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$TestExe,
    [Parameter(Mandatory)][string]$Manifest,
    [Parameter(Mandatory)][string]$Recognized,
    [Parameter(Mandatory)][string]$OutputRoot,
    [string]$Python = 'python.exe'
)
$ErrorActionPreference = 'Stop'
function Resolve-PhaseOneLocalPath([string]$Path) {
    if (-not [IO.Path]::IsPathFullyQualified($Path)) { throw 'Use an absolute path.' }
    $full = [IO.Path]::GetFullPath($Path)
    if ($full -notmatch '^[D-Z]:\\') { throw 'Use a non-system local drive.' }
    $drive = $full.Substring(0,1)
    if ((Get-PSDrive $drive).DisplayRoot -or (subst.exe) -match "^$drive\:" -or
        [IO.DriveInfo]::new($drive).DriveType -ne 'Fixed') { throw "Mapped drive $drive" }
    for ($p = $full; $p; $p = [IO.Path]::GetDirectoryName($p)) {
        if ((Test-Path -LiteralPath $p) -and
            ((Get-Item -Force -LiteralPath $p).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Linked path $p"
        }
    }
    return $full
}
try {
    $OutputRoot = Resolve-PhaseOneLocalPath $OutputRoot
    $env:TEMP = $env:TMP = $env:TMPDIR = $OutputRoot
    if ((Get-PSDrive $OutputRoot.Substring(0,1)).Free -lt 512MB) { throw 'Insufficient disk space.' }
    $repo = Resolve-PhaseOneLocalPath (Split-Path -Parent $PSScriptRoot)
    $Manifest = Resolve-PhaseOneLocalPath $Manifest
    $Recognized = Resolve-PhaseOneLocalPath $Recognized
    $TestExe = Resolve-PhaseOneLocalPath $TestExe
    $drawings = Resolve-PhaseOneLocalPath (Join-Path (Split-Path -Parent $Manifest) 'drawings')
    $audit = Resolve-PhaseOneLocalPath (Join-Path $PSScriptRoot 'sppid\phase1_tag_inventory.py')
    $pythonExe = (Get-Command $Python -CommandType Application | Select-Object -First 1).Source
    if (Test-Path -LiteralPath $OutputRoot) { throw 'Use a new output directory for each run.' }
    if ($OutputRoot.StartsWith($drawings + '\', [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Keep reports outside the input drawings.'
    }
    $files = @(Get-ChildItem -LiteralPath $drawings -Force)
    if (-not $files.Count -or ($files | Where-Object {
        $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint)
    })) { throw 'Use a flat drawing directory without links.' }
    New-Item -ItemType Directory -Path $OutputRoot -ErrorAction Stop | Out-Null
    if ([IO.Path]::GetTempPath().TrimEnd('\') -ne $OutputRoot.TrimEnd('\')) { throw 'Wrong temp path.' }
    $env:HOME = $env:USERPROFILE = $env:LOCALAPPDATA = $env:APPDATA = $OutputRoot
    $env:HOMEDRIVE = $OutputRoot.Substring(0,2)
    $env:HOMEPATH = $OutputRoot.Substring(2)
    $env:XDG_CACHE_HOME = $env:PYTHONPYCACHEPREFIX = "$OutputRoot\cache"
    $env:PYTHONDONTWRITEBYTECODE = $env:PYTHONUTF8 = $env:PYTHONNOUSERSITE = '1'
    $env:PYTHONIOENCODING = 'utf-8'
    $env:RUST_MIN_STACK = '67108864'
    $env:ICED_TEST_BACKEND = 'tiny-skia'
    $env:OCS_TAG_INPUTS = $drawings
    $OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    Set-Location -LiteralPath $repo
    $inputs = @($TestExe, $Manifest, $Recognized, $audit)
    $before = @(Get-FileHash -LiteralPath $inputs | ForEach-Object Hash)
    $before | ConvertTo-Json | Set-Content -LiteralPath "$OutputRoot\inputs.json" -Encoding utf8
    $results = @()
    foreach ($round in 1,2) {
        $env:OCS_TAG_OUTPUT = "$OutputRoot\inventory-$round.json"
        $report = "$OutputRoot\review-$round.json"
        & $TestExe phase_one_tag_inventory --ignored --test-threads=1 *> "$OutputRoot\rust-$round.log"
        if ($LASTEXITCODE -or -not (Test-Path -LiteralPath $env:OCS_TAG_OUTPUT) -or
            -not (Select-String -LiteralPath "$OutputRoot\rust-$round.log" -Pattern 'test result: ok\. 1 passed; 0 failed' -Quiet)) {
            throw "Inventory $round did not execute exactly once."
        }
        & $pythonExe -B $audit --manifest $Manifest --inventory $env:OCS_TAG_OUTPUT --recognized $Recognized --out $report *> "$OutputRoot\audit-$round.log"
        $code = $LASTEXITCODE
        if ($code -notin 0,3) { throw "Invalid evidence in round $round." }
        $results += [pscustomobject]@{
            exitCode = $code
            inventory = (Get-FileHash -LiteralPath $env:OCS_TAG_OUTPUT).Hash
            report = (Get-FileHash -LiteralPath $report).Hash
        }
        $after = @(Get-FileHash -LiteralPath $inputs | ForEach-Object Hash)
        if (($before -join ',') -ne ($after -join ',')) { throw 'Candidate or frozen input changed.' }
    }
    if ($results[0].inventory -ne $results[1].inventory -or
        $results[0].report -ne $results[1].report -or
        $results[0].exitCode -ne $results[1].exitCode) { throw 'Repeat mismatch.' }
    $summary = (Get-Content -LiteralPath $report -Raw -Encoding utf8 | ConvertFrom-Json).summary
    [pscustomobject]@{ rounds = $results; summary = $summary } |
        ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$OutputRoot\result.json" -Encoding utf8
    $summary | ConvertTo-Json -Depth 4
    exit $results[0].exitCode
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 2
}
