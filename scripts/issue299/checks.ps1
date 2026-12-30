# Read local inputs only. Never execute the installer or probe network targets.
function Test-LocalInput([string]$Path) {
    if ($Path -notmatch '\A[A-Za-z]:[\\/][^:]*\z' -or
        $Path -match '(^|[\\/])\.\.?([\\/]|$)' -or
        $Path -match '(?i)[\\/](con|prn|aux|nul|com[1-9]|lpt[1-9])(\.|[\\/]|\z)') {
        return $false
    }
    $drive = [IO.DriveInfo]::new($Path.Substring(0,2) + '\')
    if ($drive.DriveType -notin 'Fixed','Removable','CDRom') { return $false }
    $part = $drive.RootDirectory.FullName
    foreach ($segment in $Path.Substring(3).Split([char[]]'\/', [System.StringSplitOptions]::RemoveEmptyEntries)) {
        $part = [IO.Path]::Combine($part, $segment)
        try {
            if ([IO.File]::GetAttributes($part) -band [IO.FileAttributes]::ReparsePoint) { return $false }
        } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] {
            break
        }
    }
    return $true
}

function Get-PackageSnapshot($Installer, $ExpectedSha256, $Version, $Commit, $PackageKind) {
    $result = [ordered]@{package='missing-input'; version=$null; commit=$null; sha256=$null; bytes=$null}
    foreach ($field in $Installer,$ExpectedSha256,$Version,$Commit,$PackageKind) {
        if ([string]::IsNullOrWhiteSpace($field)) { return $result }
    }
    if ($Version -cnotmatch '\A[0-9]+(\.[0-9]+){1,3}([-+][a-zA-Z0-9.-]+)?\z' -or
        $Commit -notmatch '\A[0-9a-f]{40}\z' -or $ExpectedSha256 -notmatch '\A[0-9a-f]{64}\z' -or
        $PackageKind -notin 'Validation','Delivery') {
        $result.package = 'invalid-input'
        return $result
    }
    $result.version = $Version
    $result.commit = $Commit.ToLowerInvariant()
    try {
        if (!(Test-LocalInput $Installer)) {
            $result.package = 'nonlocal'
            return $result
        }
        $stream = [IO.File]::Open($Installer, 'Open', 'Read', 'Read')
        try {
            $result.bytes = $stream.Length
            $sha = [Security.Cryptography.SHA256]::Create()
            try { $result.sha256 = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','').ToLowerInvariant() }
            finally { $sha.Dispose() }
        } finally { $stream.Dispose() }
        $result.package = if (!$result.bytes) { 'empty' }
            elseif ($result.sha256 -ne $ExpectedSha256) { 'mismatch' }
            elseif ($PackageKind -eq 'Validation' -or
                [IO.Path]::GetFileName($Installer) -match '^(autopid|OpenCADStudio|.*-portable)\.exe\z') { 'validation-only' }
            else { 'match' }
    } catch { $result.package = 'unreadable' }
    return $result
}

function Test-ProductName([string]$Name) {
    return $Name -match 'AutoPID|Open\s*CAD\s*Studio'
}

function Get-EnvironmentSnapshot {
    $probe = [ordered]@{WindowsBuild=$null; Up=$null; Unknown=$null; Traces=$null}
    if ([Environment]::OSVersion.Platform -ne 'Win32NT') { return $probe }
    try {
        $probe.WindowsBuild = [Microsoft.Win32.Registry]::GetValue(
            'HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion', 'CurrentBuildNumber', $null)
    } catch { $probe.WindowsBuild = $null }
    try {
        $up = $unknown = 0
        foreach ($nic in [Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces()) {
            if ($nic.NetworkInterfaceType -eq 'Loopback') { continue }
            if ($nic.OperationalStatus -eq 'Up') { $up++ }
            elseif ($nic.OperationalStatus -ne 'Down') { $unknown++ }
        }
        $probe.Up = $up
        $probe.Unknown = $unknown
    } catch { $probe.Up = $probe.Unknown = $null }
    try {
        $hits = 0
        foreach ($root in $env:APPDATA,$env:LOCALAPPDATA,$env:ProgramData) {
            if (!(Test-LocalInput $root) -or ![IO.Directory]::Exists($root)) { throw 'Unknown profile root' }
            foreach ($name in 'AutoPID','OpenCADStudio','Open CAD Studio') {
                try {
                    [void][IO.File]::GetAttributes([IO.Path]::Combine($root, $name))
                    $hits++
                } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] { continue }
            }
        }
        foreach ($hive in 'CurrentUser','LocalMachine') {
            foreach ($view in 'Registry32','Registry64') {
                $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
                try {
                    $list = $base.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall')
                    if ($null -eq $list) { continue }
                    try {
                        foreach ($id in $list.GetSubKeyNames()) {
                            $entry = $list.OpenSubKey($id)
                            try {
                                if (Test-ProductName ($entry.GetValue('DisplayName'))) { $hits++ }
                            } finally { if ($null -ne $entry) { $entry.Dispose() } }
                        }
                    } finally { $list.Dispose() }
                } finally { $base.Dispose() }
            }
        }
        $probe.Traces = $hits
    } catch { $probe.Traces = $null }
    return $probe
}

function Get-OfflineAssessment($Probe, $Package) {
    if ($Package -ne 'match' -or $Probe.WindowsBuild -notmatch '\A[1-9][0-9]*\z') { return 'hold' }
    foreach ($key in 'Up','Unknown','Traces') {
        if ($Probe[$key] -isnot [int] -or $Probe[$key] -ne 0) { return 'hold' }
    }
    return 'manual-review'
}
