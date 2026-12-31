<#
Builds the JVM extension sidecar.

Clones the GPL-3.0 CS3 desktop client at a pinned commit (it provides the DEX->JVM
converter, Android stubs and the original CloudStream library), overlays our
sidecar/cs-sidecar module, and builds it. Output: <Root>\repo\cs-sidecar\build\install\cs-sidecar

Usage:  powershell -File scripts\setup_sidecar.ps1 [-Root C:\cs3d] [-Jdk21 <path to a JDK 21 home>]
Needs JDK 21 (the desktop client's sandbox uses the Security Manager, removed in JDK 24+).
Keep -Root short: the CloudStream library has very long file paths.
#>
param(
    [string]$Root = "C:\cs3d",
    [string]$Jdk21 = ""
)

$ErrorActionPreference = "Stop"
$PinnedCommit = "2d5a86ce2e7466494a9084776dcddd3626f633dd"
$RepoUrl = "https://github.com/errorcode26/CS3-desktop-client-unofficial.git"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
$Repo = Join-Path $Root "repo"

function Write-Step($message) { Write-Host "[setup_sidecar] $message" }

function Find-Jdk21 {
    if ($Jdk21 -and (Test-Path (Join-Path $Jdk21 "bin\java.exe"))) { return $Jdk21 }
    if ($env:JAVA_HOME -and (Test-Path (Join-Path $env:JAVA_HOME "bin\java.exe"))) { return $env:JAVA_HOME }
    $candidates = @(
        "C:\Program Files\Java\jbr-21*",
        "C:\Program Files\Java\jdk-21*",
        "C:\Program Files\Eclipse Adoptium\jdk-21*",
        "C:\Program Files\JetBrains\*\jbr"
    )
    foreach ($pattern in $candidates) {
        foreach ($dir in Get-ChildItem -Path $pattern -Directory -ErrorAction SilentlyContinue) {
            $java = Join-Path $dir.FullName "bin\java.exe"
            if ((Test-Path $java) -and ((& $java -version 2>&1 | Select-Object -First 1) -match '"21\.')) {
                return $dir.FullName
            }
        }
    }
    throw "No JDK 21 found. Install one or pass -Jdk21 <path>."
}

function Find-Python {
    foreach ($candidate in @("python", "python3")) {
        $cmd = Get-Command $candidate -ErrorAction SilentlyContinue
        if ($cmd) {
            & $cmd.Source --version *> $null
            if ($LASTEXITCODE -eq 0) { return $cmd.Source }
        }
    }
    throw "Python 3 not found on PATH (needed by patch_extension_loader.py and sidecar_stamp.py)."
}

$Python = Find-Python

if (-not (Test-Path (Join-Path $Repo ".git"))) {
    Write-Step "cloning desktop client into $Repo"
    New-Item -ItemType Directory -Force $Root | Out-Null
    git -c core.longpaths=true clone --no-checkout $RepoUrl $Repo
}
Push-Location $Repo
try {
    git config core.longpaths true
    # Not into submodules: newer upstream commits point at submodule commits that are gone;
    # the pinned one is checked out by the submodule update below.
    git fetch --quiet --no-recurse-submodules origin $PinnedCommit
    git checkout --quiet $PinnedCommit
    git submodule update --init --depth 1
} finally { Pop-Location }

Write-Step "applying overlay patches"
$Overlay = Join-Path $ProjectRoot "sidecar\overlay"
if (Test-Path $Overlay) {
    Copy-Item -Recurse -Force "$Overlay\*" $Repo
}
Write-Step "syncing ShadowUi JVM cache version check"
& $Python (Join-Path $ProjectRoot "scripts\patch_extension_loader.py") $Repo
if ($LASTEXITCODE -ne 0) { throw "patch_extension_loader.py failed" }

# Our Gradle modules (same list as scripts/prepare_sidecar_repo.sh). Only cs-sidecar is packaged;
# api-scanner is a development tool.
$Modules = @("cs-sidecar", "api-scanner")
$Settings = Join-Path $Repo "settings.gradle.kts"
foreach ($Module in $Modules) {
    Write-Step "installing module $Module"
    $Target = Join-Path $Repo $Module
    if (Test-Path $Target) { Remove-Item -Recurse -Force $Target }
    Copy-Item -Recurse (Join-Path $ProjectRoot "sidecar\$Module") $Target
    if (-not (Select-String -Path $Settings -Pattern "include\("":$Module""\)" -Quiet)) {
        Add-Content $Settings "`ninclude("":$Module"")"
    }
}
$Target = Join-Path $Repo "cs-sidecar"

$env:JAVA_HOME = Find-Jdk21
Write-Step "building with JAVA_HOME=$env:JAVA_HOME"
$MaxGradleAttempts = 3
$GradleRetryDelaySeconds = 10
$GradleHttpTimeoutMs = 60000
Push-Location $Repo
try {
    $env:GRADLE_OPTS = "-Djava.net.preferIPv4Stack=true"
    for ($attempt = 1; $attempt -le $MaxGradleAttempts; $attempt++) {
        $gradleArgs = @(
            "--no-daemon",
            "--stacktrace",
            "-Dorg.gradle.jvmargs=-Xmx4G -Dfile.encoding=UTF-8 -Djava.net.preferIPv4Stack=true",
            "-Dorg.gradle.internal.http.connectionTimeout=$GradleHttpTimeoutMs",
            "-Dorg.gradle.internal.http.socketTimeout=$GradleHttpTimeoutMs"
        )
        if ($attempt -gt 1) { $gradleArgs += "--refresh-dependencies" }
        if ($attempt -eq $MaxGradleAttempts) { $gradleArgs += "--info" }
        $gradleArgs += ":cs-sidecar:installDist"

        & .\gradlew.bat @gradleArgs
        if ($LASTEXITCODE -eq 0) { break }
        if ($attempt -eq $MaxGradleAttempts) {
            throw "gradle build failed after $MaxGradleAttempts attempts"
        }
        $waitSeconds = $attempt * $GradleRetryDelaySeconds
        Write-Warning "gradle build failed on attempt $attempt/$MaxGradleAttempts; retrying in ${waitSeconds}s with --refresh-dependencies..."
        Start-Sleep -Seconds $waitSeconds
    }
} finally { Pop-Location }

$InstallDir = Join-Path $Target "build\install\cs-sidecar"
Write-Step "packing the libraries, with the guards of the plugin sandbox"
& $Python (Join-Path $ProjectRoot "scripts\sidecar_runtime.py") pack $env:JAVA_HOME $InstallDir
if ($LASTEXITCODE -ne 0) { throw "sidecar_runtime.py pack failed" }

Write-Step "recording sidecar source fingerprint"
& $Python (Join-Path $ProjectRoot "scripts\sidecar_stamp.py") --write $InstallDir
if ($LASTEXITCODE -ne 0) { throw "sidecar_stamp.py --write failed" }

Write-Step "done. Set CS_SIDECAR_HOME=$InstallDir and CS_SIDECAR_JAVA_HOME=$env:JAVA_HOME"
