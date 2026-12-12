[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$prepare = Join-Path $PSScriptRoot '..\prepare-startup-smoke.ps1'
$guest = Join-Path $PSScriptRoot '..\startup-smoke-guest.ps1'
$temp = Join-Path ([IO.Path]::GetTempPath()) ('hts-startup-fixture-' + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $temp
function Require([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}
try {
    $old = Join-Path $temp 'baseline'
    $new = Join-Path $temp 'candidate'
    $out = Join-Path $temp 'output & path'
    $null = New-Item -ItemType Directory -Path $old,$new,$out
    $baseline = Join-Path $old 'hebergtonserv-desktop.exe'
    $candidate = Join-Path $new 'hebergtonserv-desktop.exe'
    # Deliberately non-executable bytes; the staging script must not execute either input.
    Set-Content -LiteralPath $baseline -Encoding Ascii -Value 'baseline fixture, not an executable'
    Set-Content -LiteralPath $candidate -Encoding Ascii -Value 'candidate fixture, not an executable'
    $arguments = @{
        BaselineExecutable = $baseline; CandidateExecutable = $candidate
        BaselineSha256 = (Get-FileHash -LiteralPath $baseline -Algorithm SHA256).Hash
        CandidateSha256 = (Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash
        BaselineSourceCommit = 'a' * 40; CandidateSourceCommit = 'b' * 40
        OutputRoot = $out
    }

    $invalid = $arguments.Clone()
    $invalid.BaselineSha256 = 'f' * 64
    $rejected = $false
    try { & $prepare @invalid | Out-Null } catch { $rejected = $_.Exception.Message -like '*SHA-256*' }
    Require $rejected 'The wrong executable hash was not rejected.'
    Require (@(Get-ChildItem -LiteralPath $out).Count -eq 0) 'Invalid inputs left a generated run.'

    $run = & $prepare @arguments
    $configs = @(Get-ChildItem -LiteralPath $run -Filter '*.wsb' | Sort-Object Name)
    Require (($configs.Name -join ',') -ceq '01-baseline.wsb,02-candidate.wsb,03-candidate.wsb,04-baseline.wsb') 'The A/B and B/A order was not preserved.'
    foreach ($config in $configs) {
        [xml]$xml = Get-Content -LiteralPath $config.FullName -Raw
        $wsb = $xml.Configuration
        Require ($wsb.Networking -eq 'Disable' -and $wsb.ClipboardRedirection -eq 'Disable' -and $wsb.PrinterRedirection -eq 'Disable') 'The guest is not offline and isolated.'
        $mounts = @($wsb.MappedFolders.MappedFolder)
        Require ($mounts.Count -eq 2 -and $mounts[0].ReadOnly -eq 'true' -and $mounts[1].ReadOnly -eq 'false') 'Unexpected mount scope.'
        Require ($mounts[0].SandboxFolder -ceq 'C:\HTSStartupInput' -and $mounts[1].SandboxFolder -ceq 'C:\HTSStartupOutput') 'Unexpected mount destination.'
        $role = if ($config.Name -match 'baseline') { 'baseline' } else { 'candidate' }
        Require ($mounts[0].HostFolder -ceq (Join-Path $run "$role-input") -and $mounts[1].HostFolder -ceq (Join-Path $run ($config.BaseName + '-output'))) 'Mount is not restricted to its own input/receipt.'
        Require ($wsb.LogonCommand.Command -like '*C:\HTSStartupInput\startup-smoke-guest.ps1') 'Unexpected guest command.'
        $inputFiles = @(Get-ChildItem -LiteralPath $mounts[0].HostFolder | Sort-Object Name | ForEach-Object Name)
        Require (($inputFiles -join ',') -ceq 'artifact.json,hebergtonserv-desktop.exe,startup-smoke-guest.ps1') 'Unexpected host data staged.'
        $input = Get-Content -LiteralPath (Join-Path $mounts[0].HostFolder 'artifact.json') -Raw | ConvertFrom-Json
        $hash = (Get-FileHash -LiteralPath (Join-Path $mounts[0].HostFolder 'hebergtonserv-desktop.exe') -Algorithm SHA256).Hash
        $expected = if ($role -eq 'baseline') { $arguments.BaselineSha256 } else { $arguments.CandidateSha256 }
        Require ($input.role -ceq $role -and $input.executableSha256 -ieq $expected -and $hash -ieq $expected) 'Staged bytes or receipt do not match the input.'
    }
    $rejected = $false
    try { & $guest | Out-Null } catch { $rejected = $_.Exception.Message -like '*disposable Windows Sandbox guest*' }
    Require $rejected 'The guest script did not refuse to run on the host.'
    Write-Output 'PASS: offline A/B+B/A Sandbox staging, exact input hashes, isolated mappings and host refusal.'
} finally {
    $target = (Resolve-Path -LiteralPath $temp).Path
    $prefix = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path.TrimEnd('\') + '\'
    if ($target -ne $temp -or !$target.StartsWith($prefix,[StringComparison]::OrdinalIgnoreCase) -or
        (Split-Path -Leaf $target) -notmatch '^hts-startup-fixture-[a-f0-9]{32}$') { throw 'Unexpected fixture path.' }
    Remove-Item -LiteralPath $target -Recurse -Force
}
