# This script is launched only by the generated Windows Sandbox configuration.
# It never runs against the host installation.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$BaselineVersion, [Parameter(Mandatory)][string]$CandidateVersion, [ValidateSet('MSI','NSIS')][string]$InstallerType = 'MSI')
$ErrorActionPreference = 'Stop'
$extension = if ($InstallerType -eq 'NSIS') { 'exe' } else { 'msi' }
if ($env:USERNAME -ne 'WDAGUtilityAccount' -or
    -not (Test-Path -LiteralPath ("C:\HTSInput\baseline.$extension")) -or
    -not (Test-Path -LiteralPath ("C:\HTSInput\candidate.$extension")) -or
    -not (Test-Path -LiteralPath 'C:\HTSOutput' -PathType Container)) {
    throw 'Windows Sandbox guest and dedicated mapped folders required.'
}
$report = [ordered]@{
    baseline = $BaselineVersion; candidate = $CandidateVersion; status = 'running'
    installerType = $InstallerType
    steps = @(); error = $null
}
function Add-Step([string]$Name, [object]$Details) {
    $report.steps += [ordered]@{ name = $Name; details = $Details; utc = [DateTime]::UtcNow.ToString('o') }
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath 'C:\HTSOutput\report.json' -Encoding UTF8
}
function Install-Package([string]$Name) {
    if ($InstallerType -eq 'NSIS') {
        # Tauri NSIS's documented uppercase /S silent flag. No host paths.
        $process = Start-Process -FilePath "C:\HTSInput\$Name.exe" -ArgumentList '/S' -PassThru
    } else {
        $log = "C:\HTSOutput\$Name-msi.log"
        $process = Start-Process -FilePath 'msiexec.exe' -ArgumentList "/i C:\HTSInput\$Name.msi /qn /norestart /l*v $log" -PassThru
    }
    if (-not $process.WaitForExit(180000)) { throw "$Name $InstallerType installation timed out." }
    Add-Step "$Name-$($InstallerType.ToLowerInvariant())" @{ exitCode = $process.ExitCode }
    if ($process.ExitCode -ne 0) { throw "$Name $InstallerType failed or requires reboot: $($process.ExitCode)" }
}
function Find-App([string]$Version) {
    $roots = @('HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*')
    $entries = @(Get-ItemProperty -Path $roots -ErrorAction SilentlyContinue |
        Where-Object { $_.DisplayName -match 'bergtonserv.*desktop' -and $_.DisplayVersion -eq $Version })
    if ($entries.Count -ne 1) { throw "Expected one installed entry for version $Version." }
    # NSIS can store InstallLocation surrounded by quotes. Normalize only
    # filesystem paths; never interpret registry values as shell commands.
    $locations = @($entries | ForEach-Object {
        if ($_.InstallLocation -is [string]) {
            $location = $_.InstallLocation.Trim().Trim('"')
            if ($location -match '^[A-Za-z]:\\' -and (Test-Path -LiteralPath $location -PathType Container)) { $location }
        }
    })
    foreach ($root in @($env:ProgramFiles, ${env:ProgramFiles(x86)}, (Join-Path $env:LOCALAPPDATA 'Programs'), $env:LOCALAPPDATA)) {
        if ($root -and (Test-Path -LiteralPath $root)) {
            $locations += @(Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue |
                Where-Object { $_.Name -match 'bergtonserv.*desktop' } | ForEach-Object { $_.FullName })
        }
    }
    $executables = @($locations | Select-Object -Unique | ForEach-Object {
        $path = Join-Path $_ 'hebergtonserv-desktop.exe'
        if (Test-Path -LiteralPath $path -PathType Leaf) { $path }
    } | Select-Object -Unique)
    if ($executables.Count -ne 1) { throw "Expected one installed executable for $Version." }
    $fileVersion = (Get-Item -LiteralPath $executables[0]).VersionInfo.ProductVersion
    if ($fileVersion -notmatch ('^' + [regex]::Escape($Version) + '(?:\.0)?$')) {
        throw "Unexpected executable product version: $fileVersion"
    }
    return $executables[0]
}
function Test-Startup([string]$Name, [string]$Version) {
    $app = Find-App $Version
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $app -PassThru
    try {
        $ready = $false
        do {
            Start-Sleep -Milliseconds 250
            $process.Refresh()
            if ($process.HasExited) { throw "$Name application exited before displaying a window." }
            $ready = $process.MainWindowHandle -ne 0 -and $process.Responding -and $process.MainWindowTitle -match 'bergtonserv'
        } until ($ready -or $watch.ElapsedMilliseconds -ge 60000)
        if (-not $ready) { throw "$Name application window not ready within timeout." }
        Add-Step "$Name-startup" @{ version = $Version; windowReadyMs = $watch.ElapsedMilliseconds; workingSetBytes = $process.WorkingSet64 }
    } finally {
        if (-not $process.HasExited) {
            [void]$process.CloseMainWindow()
            if (-not $process.WaitForExit(10000)) { Stop-Process -Id $process.Id -ErrorAction SilentlyContinue }
        }
    }
}
try {
    Add-Step 'guest-started' @{ networking = 'disabled by sandbox config'; user = $env:USERNAME }
    Install-Package 'baseline'
    Test-Startup 'baseline' $BaselineVersion
    # Synthetic settings only inside the disposable sandbox. No host files mapped.
    $settingsDir = Join-Path $env:APPDATA 'com.hebergtonserv.desktop'
    New-Item -ItemType Directory -Path $settingsDir -Force | Out-Null
    $settings = Join-Path $settingsDir 'settings.json'
    '{"version":1,"data":{"close_to_tray":true,"start_with_windows":false}}' | Set-Content -LiteralPath $settings -Encoding ASCII
    $before = (Get-FileHash -LiteralPath $settings -Algorithm SHA256).Hash
    Install-Package 'candidate'
    if ((Get-FileHash -LiteralPath $settings -Algorithm SHA256).Hash -ne $before) { throw 'Installer upgrade modified synthetic settings.' }
    Add-Step 'settings-preserved' @{ version = 1 }
    Test-Startup 'candidate' $CandidateVersion
    $after = Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json
    if ($after.version -ne 1 -or -not $after.data.close_to_tray) { throw 'Application startup did not preserve synthetic settings.' }
    $report.status = 'success'
} catch {
    $report.status = 'failure'
    $report.error = $_.Exception.Message
} finally {
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath 'C:\HTSOutput\report.json' -Encoding UTF8
}
if ($report.status -ne 'success') { exit 1 }
