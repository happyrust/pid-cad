param([Parameter(Mandatory)][string]$Scratch)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$scriptFile = Join-Path $PSScriptRoot 'preflight.ps1'
if ([IO.Directory]::Exists($Scratch) -or [IO.File]::Exists($Scratch)) { throw 'Provide a new scratch directory' }
[void][IO.Directory]::CreateDirectory($Scratch)
$fixture = Join-Path $Scratch '私有样本 - synthetic.exe'
[IO.File]::WriteAllBytes($fixture, [byte[]](97,98,99))
$hash = 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'
$commit = '54797529ef6d83a124477365921fb6c7d210457b'
$sample = @{
    Installer = $fixture
    ExpectedSha256 = $hash.ToUpperInvariant()
    Version = '0.1.0'
    Commit = $commit
    PackageKind = 'Delivery'
}
$count = 0
function Assert-Case($Name, $Result) {
    if (!$Result) { throw "FAIL $Name" }
    Write-Output "ok $Name"
    $script:count++
}
function Invoke-Case($Changes) {
    $params = $sample.Clone()
    foreach ($key in $Changes.Keys) { $params[$key] = $Changes[$key] }
    $raw = & $scriptFile @params
    if (($raw -join "") -match '私有样本' -or ($raw -join "").Contains($Scratch)) { throw 'Path disclosed' }
    return ($raw | ConvertFrom-Json)
}
$first = Invoke-Case @{}
Assert-Case 'match, normalized hash and size' ($first.package -eq 'match' -and $first.sha256 -ceq $hash -and $first.bytes -eq 3)
Assert-Case 'metadata and pending decisions' ($first.commit -ceq $commit -and $first.version -eq '0.1.0' -and $first.acceptance -eq 'pending' -and $first.customer -eq 'pending')
Assert-Case 'validation excluded even on exact match' ((Invoke-Case @{PackageKind='Validation'}).package -eq 'validation-only')
Assert-Case 'omitted kind never implies delivery' ((& $scriptFile -Installer $fixture -ExpectedSha256 $hash -Commit $commit -Version '0.1.0' | ConvertFrom-Json).package -eq 'validation-only')
Assert-Case 'missing prerequisites' ((& $scriptFile | ConvertFrom-Json).package -eq 'missing-input')
foreach ($key in $sample.Keys) {
    $change = @{}
    $change[$key] = ''
    Assert-Case "empty $key" ((Invoke-Case $change).package -ne 'match')
}
Assert-Case 'wrong hash' ((Invoke-Case @{ExpectedSha256='f'*64}).package -eq 'mismatch')
Assert-Case 'malformed hash' ((Invoke-Case @{ExpectedSha256=$hash + "`n"}).package -eq 'invalid-input')
Assert-Case 'short commit' ((Invoke-Case @{Commit='54797529e'}).package -eq 'invalid-input')
Assert-Case 'path as version' ((Invoke-Case @{Version=$fixture}).package -eq 'invalid-input')
Assert-Case 'directory' ((Invoke-Case @{Installer=$Scratch}).package -eq 'unreadable')
Assert-Case 'missing file' ((Invoke-Case @{Installer=$fixture+'.missing'}).package -eq 'unreadable')
Assert-Case 'network path' ((Invoke-Case @{Installer='\\example.invalid\share\none.msi'}).package -eq 'nonlocal')
Assert-Case 'alternate data stream' ((Invoke-Case @{Installer=$fixture+':data'}).package -eq 'nonlocal')
foreach ($name in 'autopid.exe','OpenCADStudio.exe','app-windows-x86_64-portable.exe') {
    $copy = Join-Path $Scratch $name
    [IO.File]::Copy($fixture, $copy)
    Assert-Case "desktop file $name" ((Invoke-Case @{Installer=$copy}).package -eq 'validation-only')
}
$locked = [IO.File]::Open($fixture, 'Open', 'Read', 'None')
try { Assert-Case 'locked file' ((Invoke-Case @{}).package -eq 'unreadable') }
finally { $locked.Dispose() }
[IO.File]::WriteAllBytes($fixture, [byte[]](97,98,100))
Assert-Case 'same length replacement' ((Invoke-Case @{}).package -eq 'mismatch')
[IO.File]::WriteAllBytes($fixture, [byte[]]@())
Assert-Case 'empty file with matching hash' ((Invoke-Case @{ExpectedSha256='e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855'}).package -eq 'empty')
. (Join-Path $PSScriptRoot 'checks.ps1')
foreach ($name in 'AutoPID 0.1.0','Open CAD Studio','OpenCADStudio') {
    Assert-Case "known product $name" (Test-ProductName $name)
}
Assert-Case 'unrelated application' (!(Test-ProductName 'Other CAD'))
$clean = @{WindowsBuild='22631'; Up=0; Unknown=0; Traces=0}
function Check-Scenario($Changes, $Expected) {
    $probe = $clean.Clone()
    foreach ($k in $Changes.Keys) { $probe[$k] = $Changes[$k] }
    $actual = Get-OfflineAssessment -Probe $probe -Package 'match'
    Assert-Case "environment $Expected $($Changes.Keys)" ($actual -eq $Expected)
}
Check-Scenario @{} 'manual-review'
Check-Scenario @{Up=1} 'hold'
Check-Scenario @{Unknown=1} 'hold'
Check-Scenario @{Traces=1} 'hold'
foreach ($key in $clean.Keys) {
    $change = @{}
    $change[$key] = $null
    Check-Scenario $change 'hold'
}
Assert-Case 'clean snapshot cannot promote validation' ((Get-OfflineAssessment -Probe $clean -Package 'validation-only') -eq 'hold')
Write-Output "$count cases passed on PowerShell $($PSVersionTable.PSVersion)"
