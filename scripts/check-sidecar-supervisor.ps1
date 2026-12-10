# Developer/CI smoke; only builds and executes repository diagnostic fixtures.
[CmdletBinding()]
param([string]$Bun = 'bun')
$ErrorActionPreference = 'Stop'
if (Test-Path variable:PSNativeCommandUseErrorActionPreference) { $PSNativeCommandUseErrorActionPreference = $false }
$root = Split-Path -Parent $PSScriptRoot
$target = $env:CARGO_TARGET_DIR
if ([string]::IsNullOrWhiteSpace($target)) { $target = Join-Path $root 'src-tauri\target' }
$target = [IO.Path]::GetFullPath($target)
$probe = Join-Path $target 'debug\examples\sidecar_probe.exe'
$dir = Join-Path ([IO.Path]::GetTempPath()) ('hts-native-sidecar-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $dir | Out-Null
Push-Location $root
try {
    cargo test --locked --manifest-path src-tauri/Cargo.toml --example sidecar_probe
    if ($LASTEXITCODE -ne 0) { throw 'Native probe unit tests failed.' }
    cargo build --locked --manifest-path src-tauri/Cargo.toml --example sidecar_probe
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $probe)) { throw 'Native probe build failed.' }
    $binary = Join-Path $dir 'diagnostic.exe'
    & $Bun build scripts/sidecar/main.ts --compile --outfile $binary
    if ($LASTEXITCODE -ne 0) { throw 'Bun diagnostic compilation failed.' }
    & $probe $binary
    if ($LASTEXITCODE -ne 0) { throw 'Native probe rejected the valid diagnostic.' }

    $fixture = Join-Path $dir 'oversized.ts'
    $bad = Join-Path $dir 'oversized.exe'
    # Deliberately non-compliant local test fixture; does not launch subprocesses.
    'process.stdout.write("x".repeat(8192)); setInterval(() => {}, 1000);' | Set-Content -LiteralPath $fixture -Encoding ASCII
    & $Bun build $fixture --compile --outfile $bad
    if ($LASTEXITCODE -ne 0) { throw 'Overflow fixture compilation failed.' }
    $result = & $probe $bad 2>&1
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 1 -or ($result | Out-String) -notmatch 'OutputLimit') { throw 'Overflow not rejected as expected.' }
    if (Get-Process -Name 'oversized' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $bad }) { throw 'Overflow fixture still running.' }

    $fixture = Join-Path $dir 'timeout.ts'
    $bad = Join-Path $dir 'timeout.exe'
    'setInterval(() => {}, 1000);' | Set-Content -LiteralPath $fixture -Encoding ASCII
    & $Bun build $fixture --compile --outfile $bad
    if ($LASTEXITCODE -ne 0) { throw 'Timeout fixture compilation failed.' }
    $result = & $probe $bad 2>&1
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 1 -or ($result | Out-String) -notmatch 'Timeout') { throw 'Timeout not rejected as expected.' }
    if (Get-Process -Name 'timeout' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $bad }) { throw 'Timeout fixture still running.' }
    'Native sidecar: valid reply, bounded output and timeout cleanup verified.'
} finally {
    Pop-Location
    Remove-Item -LiteralPath $dir -Recurse -Force
}

# Expected negative fixtures intentionally return 1. Do not propagate their exit
# code after all assertions and cleanup succeeded (GitHub pwsh checks LASTEXITCODE).
exit 0
