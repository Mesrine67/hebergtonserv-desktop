# PowerShell 7; manual operator only. Build BEFORE asking for the key.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('wisp','pterodactyl')][string]$Provider,
    [ValidateSet('v1','v2')][string]$ApiVersion = 'v1',
    [Parameter(Mandatory)][string]$BaseUrl,
    [Parameter(Mandatory)][string]$ServerIdentifier
)
$ErrorActionPreference = 'Stop'
if ($env:CI -or $env:GITHUB_ACTIONS -or $env:RUNNER_NAME) { throw 'Live testing is forbidden in CI.' }
if (Get-Process Runner.Listener,Runner.Worker -ErrorAction SilentlyContinue) {
    throw 'Stop the local GitHub runner before manual live testing; use a separate Windows test account.'
}
if ($Provider -eq 'wisp' -and $ApiVersion -ne 'v1') { throw 'WISP v2 is not verified.' }
if ($ServerIdentifier -notmatch '^[A-Za-z0-9_-]{1,128}$' -or $BaseUrl -match '[\r\n]') { throw 'Invalid panel configuration.' }
$uri = [uri]$BaseUrl
if (-not $uri.IsAbsoluteUri -or $uri.Scheme -ne 'https' -or $uri.UserInfo -or $uri.Query -or $uri.Fragment) { throw 'Use an HTTPS panel URL without credentials, query or fragment.' }
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if (git status --porcelain) { throw 'Use a clean reviewed checkout.' }
    $messages = @(cargo test --locked --manifest-path src-tauri/Cargo.toml --lib --no-run --message-format=json)
    if ($LASTEXITCODE -ne 0) { throw 'Test executable build failed.' }
    $executables = @($messages | ForEach-Object {
        $message = $_ | ConvertFrom-Json -ErrorAction Stop
        if ($message.reason -eq 'compiler-artifact' -and $message.profile.test -and
            $message.target.name -eq 'hebergtonserv_desktop_lib' -and $message.executable) {
            $message.executable
        }
    } | Select-Object -Unique)
    if ($executables.Count -ne 1 -or -not (Test-Path -LiteralPath $executables[0] -PathType Leaf)) {
        throw 'Expected exactly one application test executable.'
    }
    if (Get-Process Runner.Listener,Runner.Worker -ErrorAction SilentlyContinue) { throw 'Runner started during build.' }
    $secret = Read-Host 'Dedicated Client API key (input hidden)' -AsSecureString
    if ($secret.Length -eq 0) { $secret.Dispose(); throw 'Empty key.' }
    $process = [Diagnostics.Process]::new()
    $bstr = [IntPtr]::Zero
    try {
        $process.StartInfo.FileName = $executables[0]
        $process.StartInfo.UseShellExecute = $false
        $process.StartInfo.RedirectStandardInput = $true
        foreach ($arg in @('--ignored','--exact','--nocapture','providers::http::live_tests::panel_live_contracts')) {
            $process.StartInfo.ArgumentList.Add($arg)
        }
        if (-not $process.Start()) { throw 'Cannot launch the test executable.' }
        $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secret)
        foreach ($line in @($Provider,$ApiVersion,$BaseUrl,$ServerIdentifier)) { $process.StandardInput.WriteLine($line) }
        $process.StandardInput.WriteLine([Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr))
        $process.StandardInput.Close()
        [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
        $bstr = [IntPtr]::Zero
        if (-not $process.WaitForExit(240000)) { throw 'Live test deadline exceeded.' }
        if ($process.ExitCode -ne 0) { throw 'Live tests stopped or failed; check sanitized output.' }
    } finally {
        if ($bstr -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
        $secret.Dispose()
        try { if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() } } catch { }
        $process.Dispose()
    }
} finally { Pop-Location }
