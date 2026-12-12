# Prepare offline Windows Sandbox runs from two trusted, prebuilt executables. Never launches them.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BaselineExecutable,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{64}$')][string]$BaselineSha256,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$BaselineSourceCommit,
    [Parameter(Mandatory)][string]$CandidateExecutable,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{64}$')][string]$CandidateSha256,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$CandidateSourceCommit,
    [string]$OutputRoot = $env:TEMP
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:OS -ne 'Windows_NT') { throw 'Windows is required.' }
if ($BaselineSha256 -eq $CandidateSha256 -or $BaselineSourceCommit -eq $CandidateSourceCommit) {
    throw 'Baseline and candidate must be distinct inputs.'
}

function Get-OrdinaryLocalPath([string]$Path) {
    if ($Path -notmatch '^[A-Za-z]:\\' -or $Path.Substring(2).Contains(':')) { throw 'Use an absolute local path.' }
    $absolute = [IO.Path]::GetFullPath($Path)
    $drive = [IO.Path]::GetPathRoot($absolute)
    if ([IO.DriveInfo]::new($drive).DriveType -ne [IO.DriveType]::Fixed) { throw 'Use a local fixed disk.' }
    $segments = $absolute.Substring($drive.Length).TrimEnd('\').Split('\')
    $item = Get-Item -LiteralPath $drive -Force
    foreach ($segment in $segments) {
        if (!$segment) { continue }
        $item = Get-Item -LiteralPath (Join-Path $item.FullName $segment) -Force
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Linked paths are not accepted.' }
    }
    return $item
}

function Get-VerifiedExecutable([string]$Path, [string]$Sha256) {
    $file = Get-OrdinaryLocalPath $Path
    if ($file -isnot [IO.FileInfo] -or $file.Name -ine 'hebergtonserv-desktop.exe' -or
        $file.Length -le 0 -or $file.Length -gt 128MB) {
        throw 'Expected a bounded hebergtonserv-desktop.exe from a trusted build.'
    }
    if ((Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ine $Sha256) {
        throw 'Executable SHA-256 does not match the declared artifact.'
    }
    return $file
}

$old = Get-VerifiedExecutable $BaselineExecutable $BaselineSha256
$new = Get-VerifiedExecutable $CandidateExecutable $CandidateSha256
$root = Get-OrdinaryLocalPath $OutputRoot
if ($root -isnot [IO.DirectoryInfo]) { throw 'The output root must be an existing directory.' }
$run = Join-Path $root.FullName ('hts-startup-pairs-' + [Guid]::NewGuid().ToString('N'))
$guestScript = Join-Path $PSScriptRoot 'startup-smoke-guest.ps1'
$null = New-Item -ItemType Directory -Path $run
$inputs = @{}
foreach ($role in @('baseline','candidate')) {
    $isBaseline = $role -eq 'baseline'
    $file = if ($isBaseline) { $old } else { $new }
    $hash = if ($isBaseline) { $BaselineSha256 } else { $CandidateSha256 }
    $commit = if ($isBaseline) { $BaselineSourceCommit } else { $CandidateSourceCommit }
    $input = Join-Path $run "$role-input"
    $null = New-Item -ItemType Directory -Path $input
    $staged = Join-Path $input 'hebergtonserv-desktop.exe'
    Copy-Item -LiteralPath $file.FullName -Destination $staged
    $null = Get-VerifiedExecutable $staged $hash
    Copy-Item -LiteralPath $guestScript -Destination $input
    [ordered]@{ schema = 1; role = $role; executableSha256 = $hash.ToLowerInvariant(); declaredSourceCommit = $commit.ToLowerInvariant() } |
        ConvertTo-Json | Set-Content -LiteralPath (Join-Path $input 'artifact.json') -Encoding Ascii
    $inputs[$role] = $input
}

$cases = @('baseline','candidate','candidate','baseline')
for ($i = 0; $i -lt $cases.Count; $i++) {
    $role = $cases[$i]
    $label = "{0:00}-{1}" -f ($i + 1), $role
    $out = Join-Path $run "$label-output"
    $null = New-Item -ItemType Directory -Path $out
    $inXml = [System.Security.SecurityElement]::Escape($inputs[$role])
    $outXml = [System.Security.SecurityElement]::Escape($out)
    $config = @"
<Configuration>
  <Networking>Disable</Networking>
  <ClipboardRedirection>Disable</ClipboardRedirection>
  <PrinterRedirection>Disable</PrinterRedirection>
  <MappedFolders>
    <MappedFolder><HostFolder>$inXml</HostFolder><SandboxFolder>C:\HTSStartupInput</SandboxFolder><ReadOnly>true</ReadOnly></MappedFolder>
    <MappedFolder><HostFolder>$outXml</HostFolder><SandboxFolder>C:\HTSStartupOutput</SandboxFolder><ReadOnly>false</ReadOnly></MappedFolder>
  </MappedFolders>
  <LogonCommand><Command>powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\HTSStartupInput\startup-smoke-guest.ps1</Command></LogonCommand>
</Configuration>
"@
    [void][xml]$config
    [IO.File]::WriteAllText((Join-Path $run "$label.wsb"), $config, [Text.UTF8Encoding]::new($false))
}
Write-Output $run
