# Start from a fresh PowerShell process (-NoProfile -File), in the isolated checkout.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Baseline,
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Reader,
    [switch]$WindowsMatrix
)
$ErrorActionPreference = 'Stop'
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$run = Join-Path 'D:\CodexTests\pid-cad' ('i194-' + [guid]::NewGuid().ToString('N').Substring(0, 16))
if ([IO.Directory]::Exists($run) -or [IO.File]::Exists($run)) { throw "Test path already exists: $run" }
$env:TEMP = $env:TMP = $env:TMPDIR = $run

function Assert-LocalPath([string]$Path) {
    $item = [IO.Path]::GetFullPath($Path)
    $drive = [IO.Path]::GetPathRoot($item)
    if ($drive -notmatch '^[A-Z]:\\$' -or $drive -eq 'C:\') { throw "Unsafe drive for $Path" }
    $name = $drive.Substring(0, 1)
    $disk = Get-PSDrive -Name $name
    if ($disk.Root -ne $drive -or $disk.DisplayRoot -or (subst.exe | Select-String ("^" + $name + ":"))) {
        throw "Use a physical local volume for $Path"
    }
    while ($item) {
        if (Test-Path -LiteralPath $item) {
            $attrs = (Get-Item -LiteralPath $item -Force).Attributes
            if ($attrs -band [IO.FileAttributes]::ReparsePoint) { throw "Use physical path instead of $item" }
        }
        $item = Split-Path -Parent $item
    }
}

foreach ($path in @($repo, $PSScriptRoot, $run, "$repo\docs\automation", "$repo\docs\handoff\issue-194")) {
    Assert-LocalPath $path
}
if ((Get-PSDrive -Name D).Free -lt 1GB) { throw 'Insufficient space for isolated test evidence on D:' }
[void][IO.Directory]::CreateDirectory($run)
Assert-LocalPath $run
if ([IO.Path]::GetTempPath().TrimEnd('\') -ne $run) { throw 'Windows temporary directory mismatch' }
[IO.File]::WriteAllLines("$run\paths.txt", @($run, $repo))
$env:PSModuleAnalysisCachePath = "$run\ModuleAnalysisCache"
$env:HOMEDRIVE = 'D:'
$env:HOMEPATH = ($run + "\home").Substring(2)
$env:HOME = $env:USERPROFILE = "$run\home"
foreach ($name in @('USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME',
        'XDG_DATA_HOME', 'PYTHONPYCACHEPREFIX', 'PIP_CACHE_DIR', 'MPLCONFIGDIR', 'NUMBA_CACHE_DIR',
        'CUDA_CACHE_PATH', 'AMD_SHADER_CACHE_PATH', 'D3DSCACHE', 'SHADER_CACHE_PATH', 'SQLITE_TMPDIR',
        'CRASH_DUMP_DIR', 'OCS_E2E_EVIDENCE_DIR')) {
    $folder = if ($name -eq 'USERPROFILE') { $env:HOME } else { Join-Path $run $name }
    [void][IO.Directory]::CreateDirectory($folder)
    [Environment]::SetEnvironmentVariable($name, $folder, 'Process')
}
foreach ($name in @('PYTHONHOME', 'PYTHONPATH', 'PYTHONOPTIMIZE', 'PYTEST_ADDOPTS',
        'OCS_PID_SEED_ZIP', 'OCS_PID_SPPID_RUNNER', 'OCS_PID_SYMBOLS')) {
    Remove-Item -LiteralPath "Env:\$name" -ErrorAction SilentlyContinue
}
$env:PYTHONDONTWRITEBYTECODE = $env:PYTHONNOUSERSITE = $env:PYTHONUTF8 = '1'
$env:PYTHONIOENCODING = 'utf-8'
$env:PYTEST_DISABLE_PLUGIN_AUTOLOAD = '1'
$env:RUST_MIN_STACK = '67108864'
$env:ICED_TEST_BACKEND = 'tiny-skia'
$env:NO_PROXY = '127.0.0.1,localhost'
$python = (Get-Command python.exe -CommandType Application | Select-Object -First 1).Source
$baselinePath = (Resolve-Path -LiteralPath $Baseline).Path
$exePath = (Resolve-Path -LiteralPath $Exe).Path
$readerPath = (Resolve-Path -LiteralPath $Reader).Path
Set-Location -LiteralPath $run
Write-Output "Evidence=$run"
& $python -B -c "from pathlib import Path; import os, tempfile; p = Path(os.environ['TEMP']).resolve(); assert Path.home().resolve().parent == p; tempfile.tempdir = str(p); assert Path(tempfile.gettempdir()) == p; assert Path.cwd().resolve() == p"
if ($LASTEXITCODE) { throw 'Python workspace mismatch' }
& $python -B "$PSScriptRoot\verify.py" --baseline $baselinePath --exe $exePath --reader $readerPath --out "$run\verify"
if ($LASTEXITCODE) { throw "Regression failed in $run\verify" }
if ($WindowsMatrix) {
    & $python -B "$PSScriptRoot\window.py" --matrix --exe $exePath --reader $readerPath --out "$run\windows"
    if ($LASTEXITCODE) { throw "Window tests failed in $run\windows" }
}
