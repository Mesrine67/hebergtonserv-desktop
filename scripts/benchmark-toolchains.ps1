# Manual, isolated benchmark; never modifies the selected checkout or existing caches.
[CmdletBinding()]
param(
    [string]$Repository = (Split-Path -Parent $PSScriptRoot),
    [string]$OutputRoot = 'E:\DevCaches\hebergtonserv-desktop\toolchain-bench',
    [string]$Bun = 'bun',
    [string]$Pnpm = 'pnpm',
    [ValidateSet('pnpm-first','bun-first')][string]$Order = 'pnpm-first'
)
$ErrorActionPreference = 'Stop'
$repository = (Resolve-Path -LiteralPath $Repository).Path
$sha = (git -C $repository rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $sha -notmatch '^[a-f0-9]{40}$') { throw 'Invalid repository commit.' }
if (git -C $repository status --porcelain) { throw 'Use a clean checkout for repeatable measurements.' }
# pnpm's version manager selects packageManager relative to the project.
Push-Location $repository
try {
    $bunVersion = (& $Bun --version).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Bun unavailable.' }
    $pnpmVersion = (& $Pnpm --version).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'pnpm unavailable.' }
    $nodeVersion = (node --version).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Node unavailable.' }
} finally { Pop-Location }
$manifest = Get-Content -LiteralPath (Join-Path $repository 'package.json') -Raw | ConvertFrom-Json
if ($manifest.packageManager -ne "pnpm@$pnpmVersion" -or
    $bunVersion -ne (Get-Content -LiteralPath (Join-Path $repository '.bun-version') -Raw).Trim()) {
    throw 'Install the pinned Bun and pnpm versions before benchmarking.'
}
$run = Join-Path $OutputRoot ("bench-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
$archive = Join-Path $run 'source.tar'
git -C $repository archive --format=tar --output=$archive $sha
if ($LASTEXITCODE -ne 0) { throw 'Cannot archive selected commit.' }
$previousBunCache = $env:BUN_INSTALL_CACHE_DIR
$report = [ordered]@{
    commit = $sha; node = $nodeVersion; pnpm = $pnpmVersion; bun = $bunVersion
    os = [Environment]::OSVersion.VersionString; order = $Order
    status = 'running'; results = @(); error = $null
}
function Save-Report {
    $report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $run 'report.json') -Encoding UTF8
}
function Measure-CommandChecked([scriptblock]$Action) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    & $Action | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Benchmark command failed: exit $LASTEXITCODE" }
    $timer.Stop()
    return [math]::Round($timer.Elapsed.TotalMilliseconds)
}
function Get-ApparentBytes([string]$Path) {
    $size = (Get-ChildItem -LiteralPath $Path -Recurse -File -Force | Measure-Object Length -Sum).Sum
    return [long]$size
}
try {
    Save-Report
    $managers = if ($Order -eq 'pnpm-first') { @('pnpm','bun') } else { @('bun','pnpm') }
    foreach ($manager in $managers) {
        $cache = Join-Path $run "$manager-cache"
        New-Item -ItemType Directory -Path $cache | Out-Null
        foreach ($temperature in @('cold','warm')) {
            # Fresh source and no node_modules for both runs; warm reuses only
            # this manager's dedicated cache. Migration excluded from install time.
            $checkout = Join-Path $run "$manager-$temperature"
            New-Item -ItemType Directory -Path $checkout | Out-Null
            tar.exe -xf $archive -C $checkout
            if ($LASTEXITCODE -ne 0) { throw 'Archive extraction failed.' }
            Push-Location $checkout
            try {
                $migrationMs = $null
                if ($manager -eq 'bun') {
                    $env:BUN_INSTALL_CACHE_DIR = $cache
                    $migrationMs = Measure-CommandChecked { & $Bun pm migrate }
                    & $Bun scripts/check-bun-migration.mjs
                    if ($LASTEXITCODE -ne 0) { throw 'Bun security parity check failed.' }
                    $installMs = Measure-CommandChecked { & $Bun install --frozen-lockfile --ignore-scripts }
                    & $Bun scripts/check-bun-migration.mjs --installed
                    if ($LASTEXITCODE -ne 0) { throw 'Installed Bun security parity check failed.' }
                    $buildMs = Measure-CommandChecked { & $Bun --bun run build }
                } else {
                    $installMs = Measure-CommandChecked { & $Pnpm install --frozen-lockfile --ignore-scripts --store-dir $cache }
                    $buildMs = Measure-CommandChecked { & $Pnpm run build }
                }
                $report.results += [ordered]@{
                    manager = $manager; cacheState = $temperature; migrateMs = $migrationMs
                    installMs = $installMs; buildMs = $buildMs
                    nodeModulesApparentBytes = Get-ApparentBytes (Join-Path $checkout 'node_modules')
                    distApparentBytes = Get-ApparentBytes (Join-Path $checkout 'dist')
                    cacheApparentBytes = Get-ApparentBytes $cache
                }
                Save-Report
            } finally { Pop-Location }
        }
    }
    $report.status = 'success'
} catch {
    $report.status = 'failure'
    $report.error = $_.Exception.Message
    throw
} finally {
    $env:BUN_INSTALL_CACHE_DIR = $previousBunCache
    Save-Report
    Write-Output "Benchmark report: $(Join-Path $run 'report.json')"
}
