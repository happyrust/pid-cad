# Validate a transfer on a non-system local Windows drive. No external tools or writes.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
function Assert-LocalPath([string]$Path) {
    $p = [IO.Path]::GetFullPath($Path)
    if ($p -notmatch '^[D-Zd-z]:\\' -or $p.Substring(0,2) -eq $env:SystemDrive) {
        throw 'Use a local non-system drive.'
    }
    $drive = New-Object System.IO.DriveInfo($p.Substring(0,3))
    if ($drive.DriveType -ne [IO.DriveType]::Fixed -or
        (Get-PSDrive -Name $p.Substring(0,1)).DisplayRoot -or
        ((subst.exe) -match ('^' + $p.Substring(0,2)))) { throw 'Check drive mapping.' }
    while ($p) {
        if ((Get-Item -Force -LiteralPath $p).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw 'Linked paths are not supported.'
        }
        $p = [IO.Path]::GetDirectoryName($p)
    }
}
Assert-LocalPath $here
$manifest = Join-Path $here 'SHA256SUMS.txt'
Assert-LocalPath $manifest
$expected = @{}
foreach ($line in Get-Content -LiteralPath $manifest -Encoding UTF8) {
    if ($line -notmatch '^([a-f0-9]{64})  ([^\\:*?"<>|\r\n]+)$') {
        throw 'Invalid manifest entry.'
    }
    $name = $Matches[2]
    $sha = $Matches[1]
    if ($name.StartsWith('/') -or $name.Contains('//') -or ($name.Split('/') -contains '..') -or ($name.Split('/') -contains '.') -or
        ($name -eq 'SHA256SUMS.txt') -or $expected.ContainsKey($name)) { throw 'Invalid path.' }
    $expected[$name]=$sha
}
if (!$expected.Count) {throw 'Empty manifest.'}
function Test-Directory([string]$Folder) {
    foreach ($entry in Get-ChildItem -LiteralPath $Folder -Force) {
        if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw 'Linked entry.'}
        if ($entry.PSIsContainer) { Test-Directory $entry.FullName; continue }
        $key = $entry.FullName.Substring($here.Length+1).Replace('\','/')
        if ($key -eq 'SHA256SUMS.txt') {continue}
        if (!$expected.ContainsKey($key)) {throw 'Unexpected file in input package.'}
        if ((Get-FileHash -LiteralPath $entry.FullName -Algorithm SHA256).Hash -ne $expected[$key]) {
            throw "Digest mismatch: $key"
        }
        $expected.Remove($key)
    }
}
Test-Directory $here
if ($expected.Count) {throw 'Incomplete transfer.'}
Write-Output 'Transfer integrity OK. No SPPID, Oracle or VMware operations performed. Not an acceptance decision.'
