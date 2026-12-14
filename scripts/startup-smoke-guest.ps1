# Runs only inside the offline Windows Sandbox created by prepare-startup-smoke.ps1.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$inputRoot = 'C:\HTSStartupInput'
$outputRoot = 'C:\HTSStartupOutput'
$receipt = Join-Path $outputRoot 'startup.json'
if ($env:USERNAME -ne 'WDAGUtilityAccount' -or $env:USERPROFILE -ine 'C:\Users\WDAGUtilityAccount' -or
    !(Test-Path -LiteralPath $inputRoot -PathType Container) -or !(Test-Path -LiteralPath $outputRoot -PathType Container)) {
    throw 'A disposable Windows Sandbox guest with dedicated mappings is required.'
}
if (Test-Path -LiteralPath $receipt) { throw 'The guest result already exists. Prepare a new run instead of overwriting it.' }
$artifact = Get-Content -LiteralPath (Join-Path $inputRoot 'artifact.json') -Raw | ConvertFrom-Json
if ($artifact.schema -ne 1 -or $artifact.role -cnotin @('baseline','candidate') -or
    $artifact.executableSha256 -notmatch '^[a-f0-9]{64}$' -or $artifact.declaredSourceCommit -notmatch '^[a-f0-9]{40}$') {
    throw 'Invalid artifact record.'
}
$report = [ordered]@{
    schema = 1
    role = $artifact.role
    declaredSourceCommit = $artifact.declaredSourceCommit
    executableSha256 = $artifact.executableSha256
    status = 'running'
    stage = 'verify-executable'
    windowsVersion = [Environment]::OSVersion.Version.ToString()
    registeredWebView2Versions = @()
    nativeWindowMs = $null
    welcomeButtonReadyMs = $null
    hostWorkingSetBytes = $null
    hostPrivateBytes = $null
    hostCpuMs = $null
}
$process = $null
function Write-Receipt {
    $report | ConvertTo-Json | Set-Content -LiteralPath $receipt -Encoding Ascii
}
try {
    # Never run input over a host installation; both the binary and data folder are guest-local.
    $staged = Join-Path $inputRoot 'hebergtonserv-desktop.exe'
    $local = Join-Path $env:LOCALAPPDATA ('HTSStartupSmoke-' + [Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $local
    $app = Join-Path $local 'hebergtonserv-desktop.exe'
    Copy-Item -LiteralPath $staged -Destination $app
    if ((Get-FileHash -LiteralPath $app -Algorithm SHA256).Hash -ine $artifact.executableSha256) { throw 'Artifact digest mismatch.' }
    $env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $local 'webview-profile'

    $report.stage = 'webview2-prerequisite'
    $client = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $versions = @(
        foreach ($hive in @('HKLM:\SOFTWARE\WOW6432Node','HKLM:\SOFTWARE','HKCU:\SOFTWARE')) {
            $pv = Get-ItemPropertyValue -LiteralPath "$hive\Microsoft\EdgeUpdate\Clients\$client" -Name pv -ErrorAction SilentlyContinue
            if ($pv -match '^\d+\.\d+\.\d+\.\d+$' -and [version]$pv -gt [version]'0.0.0.0') { $pv }
        }
    )
    $report.registeredWebView2Versions = @($versions | Sort-Object -Unique)
    if (!$report.registeredWebView2Versions.Count) { throw 'The offline guest has no registered WebView2 Runtime.' }

    $report.stage = 'uia-setup'
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
    $name = 'D' + [char]0xE9 + 'marrer H' + [char]0xE9 + 'bergTonServ'
    $conditions = [Windows.Automation.Condition[]]@(
        [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, $name),
        [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button),
        [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::IsEnabledProperty, $true),
        [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::IsOffscreenProperty, $false)
    )
    $condition = [Windows.Automation.AndCondition]::new($conditions)

    $report.stage = 'launch'
    Write-Receipt
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $app -WorkingDirectory $local -PassThru
    do {
        $process.Refresh()
        if ($process.HasExited) { throw 'App exited during startup.' }
        if ($process.MainWindowHandle -ne 0 -and $process.Responding) {
            if ($null -eq $report.nativeWindowMs) {
                $report.nativeWindowMs = $timer.ElapsedMilliseconds
                $report.stage = 'welcome-button'
                Write-Receipt
            }
            $window = [Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
            if ($window.FindFirst([Windows.Automation.TreeScope]::Descendants, $condition)) {
                $report.welcomeButtonReadyMs = $timer.ElapsedMilliseconds
                break
            }
        }
        Start-Sleep -Milliseconds 100
    } while ($timer.ElapsedMilliseconds -lt 60000)
    if ($null -eq $report.welcomeButtonReadyMs -or $report.welcomeButtonReadyMs -gt 60000) {
        throw 'The visible welcome action was not observed within the startup budget.'
    }
    $process.Refresh()
    $report.hostWorkingSetBytes = $process.WorkingSet64
    $report.hostPrivateBytes = $process.PrivateMemorySize64
    $report.hostCpuMs = [math]::Round($process.TotalProcessorTime.TotalMilliseconds, 3)
    $report.stage = 'completed'
    $report.status = 'success'
} catch {
    # Keep executable paths, machine names and exception details out of portable receipts.
    $report.status = 'failure'
} finally {
    Write-Receipt
    if ($process) {
        try {
            if (!$process.HasExited) {
                [void]$process.CloseMainWindow()
                if (!$process.WaitForExit(5000)) { $process.Kill() }
            }
        } finally { $process.Dispose() }
    }
}
if ($report.status -ne 'success') { exit 1 }
