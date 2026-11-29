<#
.SYNOPSIS
    CloudStream extension recorder: what the desktop runtime lacks for video plugins.

.DESCRIPTION
    Discovers every repository of a seed repository (e.g. AggregatorRepo) via cs-sidecar, keeps the video
    plugins only (the app's content rule), then either scans them statically for Android /
    CloudStream API gaps (-Mode scan, default: replies\api_gaps.md) or loads each one in sidecar
    workers (-Mode load: replies\summary.md). Excluded plugins: replies\excluded_plugins.json.

.PARAMETER Mode
    scan (default): static API gap report. load: load every plugin in sidecar workers.
    smoke: use every plugin like a viewer (home, search, details, links, playable) and sort each
    failure into ours / the site's / expected: replies\smoke.md. Exit code 1 when one is ours.

.PARAMETER RepoUrl
    The URL of the repository to record. Defaults to CS_RECORDER_SEED_URL or
    local_data\extension_recorder\seed_repository.txt (real repositories stay out of git: RULES.md).

.PARAMETER OnlyRepo
    Read only RepoUrl's own plugin lists (a repository without an aggregator plugin).

.PARAMETER Plugins
    Comma-separated internal names: work on these plugins only.

.PARAMETER MaxPlugins
    Limit the number of plugins to test (0 = test all discovered plugins).

.PARAMETER Workers
    Number of concurrent sidecar worker processes to run in parallel (default: 4).

.PARAMETER SidecarHome
    Path to the installed cs-sidecar directory. Auto-detected if omitted.

.PARAMETER ScannerHome
    Path to the installed api-scanner directory (scan mode). Auto-detected if omitted
    (scripts\setup_sidecar.ps1, then gradlew :api-scanner:installDist in C:\cs3d\repo).

.PARAMETER Jdk21
    Path to the JDK 21 installation home directory. Auto-detected if omitted.

.PARAMETER TimeoutSec
    Timeout in seconds for each plugin load operation (default: 45).

.PARAMETER Untrusted
    If specified, enables static bytecode security verifier (blocks HttpURLConnection/threads).
    By default, trusted mode is enabled to match CloudStream verified behavior.

.EXAMPLE
    .\record_extensions.cmd
    # Static API gap scan of every video plugin

.PARAMETER Trusted
    Smoke mode: load plugins trusted (default untrusted, as the app installs them).

.PARAMETER Query
    Smoke mode: search words to try when a home page offers no title.

.PARAMETER Compare
    Smoke mode: an earlier replies\smoke.json. The report says which plugins got worse or better,
    and the run fails (exit code 1) when one got worse.

.PARAMETER Cloudflare
    Smoke mode: window (default) opens the app's verify window when a site sends a Cloudflare
    challenge, for you to solve; decline answers no at once (unattended runs).

.EXAMPLE
    .\record_extensions.cmd -Mode smoke -OnlyRepo -RepoUrl https://raw.githubusercontent.com/<owner>/<repo>/refs/heads/main/repo.json
    # Use every arabic-repo plugin like a viewer

.EXAMPLE
    .\record_extensions.cmd -Mode load -Workers 8
    # Load every video plugin in 8 parallel sidecars
#>
[CmdletBinding()]
param(
    [ValidateSet("scan", "load", "smoke")]
    [string]$Mode = "scan",
    [string]$RepoUrl = "",
    [switch]$OnlyRepo,
    [string]$Plugins = "",
    [int]$MaxPlugins = 0,
    [int]$Workers = 4,
    [string]$SidecarHome = "",
    [string]$ScannerHome = "",
    [string]$Jdk21 = "",
    [int]$TimeoutSec = 45,
    [switch]$Untrusted,
    [switch]$Trusted,
    [string[]]$Query = @(),
    [ValidateSet("window", "decline")]
    [string]$Cloudflare = "window",
    [string]$Compare = ""
)

$ErrorActionPreference = "Stop"
$ScriptDir = $PSScriptRoot

# Locate Python
$PythonExe = (Get-Command python.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1)
if (-not $PythonExe) {
    $PythonExe = (Get-Command py.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1)
}
if (-not $PythonExe) {
    Write-Error "Python 3 is required to run the extension recorder, but was not found in PATH."
    exit 1
}

$RecorderPy = Join-Path $ScriptDir "recorder.py"
if (-not (Test-Path $RecorderPy)) {
    Write-Error "Could not find recorder.py in $ScriptDir"
    exit 1
}

$Arguments = @(
    $RecorderPy,
    "--mode", $Mode,
    "--timeout", $TimeoutSec,
    "--workers", $Workers
)

if ($RepoUrl) {
    $Arguments += @("--repo-url", $RepoUrl)
}
if ($OnlyRepo) {
    $Arguments += "--only-repo"
}
if ($Plugins) {
    $Arguments += @("--plugins", $Plugins)
}
if ($MaxPlugins -gt 0) {
    $Arguments += @("--max-plugins", $MaxPlugins)
}
if ($SidecarHome) {
    $Arguments += @("--sidecar-home", $SidecarHome)
}
if ($ScannerHome) {
    $Arguments += @("--scanner-home", $ScannerHome)
}
if ($Jdk21) {
    $Arguments += @("--jdk21", $Jdk21)
}
if ($Untrusted) {
    $Arguments += "--untrusted"
}
if ($Trusted) {
    $Arguments += "--trusted"
}
$Arguments += @("--cloudflare", $Cloudflare)
if ($Compare) {
    $Arguments += @("--compare", $Compare)
}
foreach ($Word in $Query) {
    $Arguments += @("--query", $Word)
}

# Execute python script and pass through all output directly
& $PythonExe $Arguments
exit $LASTEXITCODE
