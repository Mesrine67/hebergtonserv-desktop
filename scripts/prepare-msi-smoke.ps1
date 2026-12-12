# Prepare an isolated, offline MSI or NSIS upgrade smoke test. Never install on the host.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BaselineTag,
    [Parameter(Mandatory)][string]$CandidateTag,
    [Parameter(Mandatory)][string]$BaselineDirectory,
    [Parameter(Mandatory)][string]$CandidateDirectory,
    [string]$OutputRoot = 'E:\DevCaches\hebergtonserv-desktop\msi-smoke',
    [ValidateSet('MSI','NSIS')][string]$InstallerType = 'MSI',
    [switch]$Launch
)
$ErrorActionPreference = 'Stop'
$repository = 'Mesrine67/hebergtonserv-desktop'
$extension = if ($InstallerType -eq 'NSIS') { 'exe' } else { 'msi' }
$assetPattern = if ($InstallerType -eq 'NSIS') { '*_x64-setup.exe' } else { '*_x64_en-US.msi' }
foreach ($tag in @($BaselineTag, $CandidateTag)) {
    if ($tag -notmatch '^v\d+\.\d+\.\d+$') { throw 'Expected a stable version tag.' }
}
$baseline = [version]$BaselineTag.Substring(1)
$candidate = [version]$CandidateTag.Substring(1)
if ($baseline -ge $candidate) { throw 'Candidate version must be newer than baseline.' }

function Get-VerifiedInstaller([string]$Tag, [string]$Directory) {
    $release = gh release view $Tag --repo $repository --json tagName,isDraft,isPrerelease,assets | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $release.tagName -ne $Tag -or $release.isDraft -or $release.isPrerelease) {
        throw "Expected a published stable release: $Tag"
    }
    $installer = @($release.assets | Where-Object { $_.name -like $assetPattern })
    if ($installer.Count -ne 1 -or $installer[0].digest -notmatch '^sha256:[a-f0-9]{64}$') {
        throw "Expected exactly one x64 $InstallerType with SHA-256 metadata: $Tag"
    }
    if ($installer[0].name -notmatch '^[A-Za-z0-9._-]+$') { throw 'Unexpected installer name.' }
    $path = Join-Path (Resolve-Path -LiteralPath $Directory).Path $installer[0].name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Installer missing: $Tag" }
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    if ('sha256:' + $hash -ne $installer[0].digest -or (Get-Item -LiteralPath $path).Length -ne $installer[0].size) {
        throw "Installer integrity check failed: $Tag"
    }
    return @{ Path = $path; Hash = $hash }
}
$old = Get-VerifiedInstaller $BaselineTag $BaselineDirectory
$new = Get-VerifiedInstaller $CandidateTag $CandidateDirectory
$run = Join-Path $OutputRoot ("upgrade-" + $InstallerType.ToLowerInvariant() + "-" + [guid]::NewGuid().ToString('N'))
$inputDirectory = Join-Path $run 'input'
$outputDirectory = Join-Path $run 'output'
New-Item -ItemType Directory -Path $inputDirectory, $outputDirectory | Out-Null
Copy-Item -LiteralPath $old.Path -Destination (Join-Path $inputDirectory ("baseline." + $extension))
Copy-Item -LiteralPath $new.Path -Destination (Join-Path $inputDirectory ("candidate." + $extension))
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'msi-smoke-guest.ps1') -Destination $inputDirectory
foreach ($item in @(@{Name=("baseline." + $extension); Hash=$old.Hash}, @{Name=("candidate." + $extension); Hash=$new.Hash})) {
    if ((Get-FileHash -LiteralPath (Join-Path $inputDirectory $item.Name) -Algorithm SHA256).Hash.ToLowerInvariant() -ne $item.Hash) {
        throw 'Staged installer integrity check failed.'
    }
}
$inXml = [System.Security.SecurityElement]::Escape((Resolve-Path -LiteralPath $inputDirectory).Path)
$outXml = [System.Security.SecurityElement]::Escape((Resolve-Path -LiteralPath $outputDirectory).Path)
$config = @"
<Configuration>
  <Networking>Disable</Networking>
  <ClipboardRedirection>Disable</ClipboardRedirection>
  <PrinterRedirection>Disable</PrinterRedirection>
  <MappedFolders>
    <MappedFolder><HostFolder>$inXml</HostFolder><SandboxFolder>C:\HTSInput</SandboxFolder><ReadOnly>true</ReadOnly></MappedFolder>
    <MappedFolder><HostFolder>$outXml</HostFolder><SandboxFolder>C:\HTSOutput</SandboxFolder><ReadOnly>false</ReadOnly></MappedFolder>
  </MappedFolders>
  <LogonCommand><Command>powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\HTSInput\msi-smoke-guest.ps1 -BaselineVersion $baseline -CandidateVersion $candidate -InstallerType $InstallerType</Command></LogonCommand>
</Configuration>
"@
$wsb = Join-Path $run 'upgrade.wsb'
[IO.File]::WriteAllText($wsb, $config, [Text.UTF8Encoding]::new($false))
[void][xml](Get-Content -LiteralPath $wsb -Raw)
Write-Output "Prepared: $wsb"
Write-Output "Report directory: $outputDirectory"
if ($Launch) {
    if (Get-Process WindowsSandbox,WindowsSandboxClient,vmmemWSB -ErrorAction SilentlyContinue) {
        throw 'A Windows Sandbox session already exists; refusing to interrupt it.'
    }
    $sandbox = Get-Command WindowsSandbox.exe -ErrorAction Stop
    Start-Process -FilePath $sandbox.Source -ArgumentList ('"' + $wsb + '"')
}
