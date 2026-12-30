# #299 local preflight. JSON on stdout, no installation or acceptance action.
param(
    [string]$Installer,
    [string]$ExpectedSha256,
    [string]$Version,
    [string]$Commit,
    [string]$PackageKind = 'Validation'
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'checks.ps1')
$result = Get-PackageSnapshot $Installer $ExpectedSha256 $Version $Commit $PackageKind
$result.environment = Get-EnvironmentSnapshot
$result.assessment = Get-OfflineAssessment $result.environment $result.package
$result.acceptance = 'pending'
$result.customer = 'pending'
$result.utc = [DateTime]::UtcNow.ToString('o')
$result | ConvertTo-Json -Depth 3 -Compress
