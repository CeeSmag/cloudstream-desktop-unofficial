# Builds the Windows (x64) release files for the Slint desktop shell (app_shell + ui_slint):
#
#   CloudStream_<ver>_x64-setup.exe       installer (NSIS)
#   CloudStream_<ver>_x64_portable.exe    single-file portable
#
#   .\scripts\build_release.ps1                    # both
#   .\scripts\build_release.ps1 -Kind portable     # only one: installer or portable
#
# The Linux AppImage is built by scripts/build_release.sh. GitHub builds all of them
# (.github/workflows/release.yml), or run each script on its own OS.
#
# Needs: the Rust MSVC toolchain, NSIS (makensis; for -Kind installer|all), and the extension
# sidecar built once with scripts\setup_sidecar.ps1. Every package carries what the app needs to
# run on a clean PC: libmpv, vulkan-1.dll, WebView2Loader.dll, ANGLE, the sidecar and a Java runtime (linked from
# a JDK 21 of this PC). What is downloaded lies in target\bundle-cache. Results land in .\dist.
param(
    [ValidateSet('all', 'installer', 'portable')][string]$Kind = 'all',
    [string]$SidecarHome = 'C:\cs3d\repo\cs-sidecar\build\install\cs-sidecar',
    # Where to take libmpv-2.dll from; when absent it is downloaded (mpv-winbuild, latest).
    [string]$LibMpv = 'C:\cs3d\mpv\libmpv-2.dll',
    # vulkan-1.dll (the Vulkan loader) that libmpv imports; PCs without a GPU driver lack it and libmpv
    # then fails to load. Default: scripts\vendor\vulkan\x64\vulkan-1.dll (kept in the repo).
    [string]$VulkanDll = '',
    # WebView2Loader.dll that cloudstream-verify.exe loads; when absent it is taken from the pinned
    # Microsoft.Web.WebView2 NuGet package (checked against $webView2Sha256 below).
    [string]$WebView2Loader = '',
    # Folder with ANGLE's libEGL.dll and libGLESv2.dll, which draw the window so that videos can be shown
    # behind it; when absent they are taken from the pinned Electron release (checked against
    # $electronSha256 below).
    [string]$AngleFolder = '',
    # The JDK 21 the shipped Java runtime is linked from. Default: JAVA_HOME, or the newest one under
    # Program Files.
    [string]$Jdk21 = '',
    [string]$OutDir = ''
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$repoRoot = Split-Path -Parent $PSScriptRoot
$iconDir = Join-Path $repoRoot 'crates\app_shell\icons'
$cache = Join-Path $repoRoot 'target\bundle-cache'
$stageRoot = Join-Path $repoRoot 'target\bundle-stage'
# Windows' own, by its full path: started from Git Bash, `tar` is Git's, which takes the G of G:\ for a computer.
$tar = Join-Path $env:SystemRoot 'System32\tar.exe'
if (-not $OutDir) { $OutDir = Join-Path $repoRoot 'dist' }
$cargoToml = Get-Content (Join-Path $repoRoot 'Cargo.toml') -Raw
if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw 'Could not read workspace version from Cargo.toml.'
}
$version = $Matches[1]
$triple = 'x86_64-pc-windows-msvc'
# The NuGet package that carries WebView2Loader.dll. To move to a newer one, see docs/RELEASING.md.
$webView2Version = '1.0.3800.47'
$webView2Sha256 = '56C9F26BDD07916A2D1949FB58A5C7E434DFA1173577DCA879206050C4E718DB'
# The Electron release whose ANGLE files are shipped: the ANGLE project publishes no Windows files itself. To
# move to a newer one, see docs/RELEASING.md.
$electronVersion = '43.10.1'
$electronSha256 = 'FF9986831BF094C492CAA2CFC34C0A8A769841F0973866F23F24388B8041C15A'
$angleDlls = 'libEGL.dll', 'libGLESv2.dll'
# Everything that has to lie beside cloudstream.exe.
$shippedDlls = @('libmpv-2.dll', 'vulkan-1.dll', 'WebView2Loader.dll') + $angleDlls

$started = Get-Date
$logDir = Join-Path $repoRoot 'target\bundle-logs'

function Get-Elapsed([datetime]$since) { '{0:mm\:ss}' -f ((Get-Date) - $since) }

function Write-Step([string]$text) {
    Write-Host "`n[$(Get-Elapsed $started)] ==> $text" -ForegroundColor Cyan
}

function Format-Argument([string]$argument) {
    if ($argument -eq '' -or $argument -match '[\s"]') { return '"' + $argument.Replace('"', '\"') + '"' }
    return $argument
}

function Get-LastLine([string[]]$files) {
    foreach ($file in ($files | Sort-Object { (Get-Item $_ -ErrorAction SilentlyContinue).LastWriteTime } -Descending)) {
        $line = Get-Content $file -Tail 3 -ErrorAction SilentlyContinue | Where-Object { $_.Trim() } | Select-Object -Last 1
        if ($line) { return ($line -replace '\x1b\[[0-9;]*m', '').Trim() }
    }
    return ''
}

# Runs a program, shows that it is alive every few seconds (time spent and the last thing it
# printed) and stops with its output if it fails. The full output is kept in target\bundle-logs.
function Invoke-Native([string]$what, [string]$program, [string[]]$arguments) {
    New-Item -ItemType Directory -Force $logDir | Out-Null
    $slug = ($what -replace '[^A-Za-z0-9]+', '-').Trim('-').ToLower()
    $out = Join-Path $logDir "$slug.out.log"
    $err = Join-Path $logDir "$slug.err.log"
    $began = Get-Date
    Write-Host "    $what ..."
    $process = Start-Process -FilePath $program -ArgumentList (($arguments | ForEach-Object { Format-Argument $_ }) -join ' ') `
        -NoNewWindow -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
    # Reading the handle keeps the exit code available in Windows PowerShell 5.1.
    $null = $process.Handle
    $frames = '|', '/', '-', [string][char]92
    $tick = 0
    $last = ''
    $width = 100
    try { $width = [Math]::Max(40, $Host.UI.RawUI.WindowSize.Width - 1) } catch { $width = 100 }
    while (-not $process.WaitForExit(200)) {
        $tick++
        if ($tick % 5 -eq 1) { $last = Get-LastLine @($out, $err) }
        $line = '    {0} {1}  {2}  {3}' -f $frames[$tick % 4], (Get-Elapsed $began), $what, $last
        if ($line.Length -gt $width) { $line = $line.Substring(0, $width - 3) + '...' }
        Write-Host ("`r" + $line.PadRight($width)) -NoNewline -ForegroundColor DarkGray
    }
    Write-Host ("`r" + (' ' * $width) + "`r") -NoNewline
    $process.WaitForExit()
    if ($process.ExitCode -ne 0) {
        Write-Host "`n--- last lines of the output ($out / $err) ---" -ForegroundColor Yellow
        Get-Content $out, $err -Tail 25 -ErrorAction SilentlyContinue | Write-Host
        throw "$what failed (exit code $($process.ExitCode)). Full output: $logDir"
    }
    Write-Host ("    done: {0} ({1})" -f $what, (Get-Elapsed $began)) -ForegroundColor Green
}

function Get-Download([string]$url, [string]$file) {
    if (Test-Path $file) { return }
    Write-Host "    downloading $url"
    New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null
    # curl prints its progress meter on stderr; that must not count as an error.
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { curl.exe -L -f --progress-bar -o "$file.part" $url 2>&1 | Out-Host } finally { $ErrorActionPreference = $previous }
    if ($LASTEXITCODE -ne 0) { throw "Downloading $url failed (curl exit code $LASTEXITCODE)." }
    Move-Item "$file.part" $file
}

# Runs scripts\sidecar_runtime.py, shows what it says and gives its exit code.
function Invoke-SidecarRuntime([string[]]$arguments) {
    # What it prints on stderr is for reading; the exit code says whether it worked.
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & (Find-Python) (Join-Path $PSScriptRoot 'sidecar_runtime.py') @arguments 2>&1 | ForEach-Object { Write-Host "    $_" } }
    finally { $ErrorActionPreference = $previous }
    return $LASTEXITCODE
}

# The Java runtime that ships: linked from a JDK 21 of this PC with only the parts a sidecar uses. Without such a
# JDK, the whole runtime of Temurin 21, downloaded once.
function Get-Jre {
    Write-Step 'Java runtime'
    $small = Join-Path $cache 'java-runtime-x64'
    $arguments = @('java', $SidecarHome, $small) + @($Jdk21 | Where-Object { $_ })
    $exitCode = Invoke-SidecarRuntime $arguments
    if ($exitCode -eq 0) { return $small }
    if ($exitCode -ne 3) { throw 'Making the Java runtime failed.' }
    Write-Warning 'Shipping the whole Temurin runtime instead: about 75 MB more on disk. Install a JDK 21 or pass -Jdk21.'
    $folder = Join-Path $cache 'jre-x64'
    if (Test-Path (Join-Path $folder 'bin\java.exe')) { return $folder }
    $api = 'https://api.adoptium.net/v3/assets/latest/21/hotspot?architecture=x64&image_type=jre&os=windows'
    $release = (Invoke-RestMethod -Uri $api -UseBasicParsing) | Select-Object -First 1
    $zip = Join-Path $cache (Split-Path $release.binary.package.link -Leaf)
    Get-Download $release.binary.package.link $zip
    $unpacked = Join-Path $cache 'jre-x64-unpacked'
    if (Test-Path $unpacked) { Remove-Item $unpacked -Recurse -Force }
    Expand-Archive $zip -DestinationPath $unpacked
    $inner = Get-ChildItem $unpacked -Directory | Select-Object -First 1
    if (Test-Path $folder) { Remove-Item $folder -Recurse -Force }
    Move-Item $inner.FullName $folder
    Remove-Item $unpacked -Recurse -Force
    return $folder
}

function Get-LibMpv {
    if ($LibMpv -and (Test-Path $LibMpv)) { return $LibMpv }
    $file = Join-Path $cache 'libmpv-x86_64\libmpv-2.dll'
    if (Test-Path $file) { return $file }
    Write-Step 'libmpv (mpv-winbuild)'
    $latest = Invoke-RestMethod -Uri 'https://api.github.com/repos/zhongfly/mpv-winbuild/releases/latest' -UseBasicParsing
    $asset = $latest.assets | Where-Object { $_.name -match '^mpv-dev-x86_64-\d' } | Select-Object -First 1
    if (-not $asset) { throw 'No x86_64 libmpv package in the latest mpv-winbuild release.' }
    $archive = Join-Path $cache $asset.name
    Get-Download $asset.browser_download_url $archive
    $unpacked = Join-Path $cache 'libmpv-x86_64-unpacked'
    New-Item -ItemType Directory -Force $unpacked | Out-Null
    Invoke-Native 'Unpacking libmpv' $tar @('-xf', $archive, '-C', $unpacked)
    $dll = Get-ChildItem $unpacked -Recurse -Filter 'libmpv-2.dll' | Select-Object -First 1
    if (-not $dll) { throw "libmpv-2.dll is not in $($asset.name)." }
    New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null
    Copy-Item $dll.FullName $file
    Remove-Item $unpacked -Recurse -Force
    return $file
}

# The Vulkan loader libmpv-2.dll imports; shipped beside it so a PC without a GPU driver can load libmpv.
# The build stops when it is missing or is built for another CPU type.
function Get-VulkanLoader {
    $vendored = Join-Path $PSScriptRoot 'vendor\vulkan\x64\vulkan-1.dll'
    $found = @($VulkanDll, $vendored) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $found) { throw "vulkan-1.dll not found. Expected $vendored (see scripts\vendor\vulkan\README.md) or pass -VulkanDll." }
    Assert-X64Pe $found
    return $found
}

# Stops the build when a DLL is built for another CPU type than x64.
function Assert-X64Pe([string]$file) {
    $bytes = [IO.File]::ReadAllBytes($file)
    $machine = '{0:X4}' -f [BitConverter]::ToUInt16($bytes, [BitConverter]::ToInt32($bytes, 0x3C) + 4)
    if ($machine -ne '8664') { throw "$file is built for CPU type $machine, but the x64 build needs 8664." }
}

# The WebView2 loader cloudstream-verify.exe loads at run time (CreateCoreWebView2Environment). Windows
# does not carry it, only the WebView2 runtime it starts, so it ships beside the program.
function Get-WebView2Loader {
    if ($WebView2Loader) {
        if (-not (Test-Path $WebView2Loader)) { throw "-WebView2Loader $WebView2Loader does not exist." }
        Assert-X64Pe $WebView2Loader
        return $WebView2Loader
    }
    $file = Join-Path $cache "webview2loader-x64\$webView2Version\WebView2Loader.dll"
    if (-not (Test-Path $file)) {
        $package = Join-Path $cache "microsoft.web.webview2.$webView2Version.nupkg"
        Get-Download "https://www.nuget.org/api/v2/package/Microsoft.Web.WebView2/$webView2Version" $package
        $hash = (Get-FileHash $package -Algorithm SHA256).Hash
        if ($hash -ne $webView2Sha256) {
            Remove-Item $package -Force
            throw "Microsoft.Web.WebView2 $webView2Version has SHA256 $hash, expected $webView2Sha256 (the download was removed)."
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead($package)
        try {
            $entry = $zip.Entries | Where-Object { $_.FullName -eq 'build/native/x64/WebView2Loader.dll' } | Select-Object -First 1
            if (-not $entry) { throw "build/native/x64/WebView2Loader.dll is not in $package." }
            New-Item -ItemType Directory -Force (Split-Path $file) | Out-Null
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $file, $true)
        } finally { $zip.Dispose() }
    }
    Assert-X64Pe $file
    return $file
}

# ANGLE (OpenGL ES on Direct3D 11): two files beside the program. Without them the app still runs, but the
# graphics driver draws the window and every picture of a video passes through it.
function Get-AngleFolder {
    if ($AngleFolder) {
        foreach ($name in $angleDlls) {
            if (-not (Test-Path (Join-Path $AngleFolder $name))) { throw "-AngleFolder $AngleFolder has no $name." }
            Assert-X64Pe (Join-Path $AngleFolder $name)
        }
        return $AngleFolder
    }
    $folder = Join-Path $cache "angle-x64\electron-$electronVersion"
    if ($angleDlls | Where-Object { -not (Test-Path (Join-Path $folder $_)) }) {
        $package = Join-Path $cache "electron-v$electronVersion-win32-x64.zip"
        Get-Download "https://github.com/electron/electron/releases/download/v$electronVersion/electron-v$electronVersion-win32-x64.zip" $package
        $hash = (Get-FileHash $package -Algorithm SHA256).Hash
        if ($hash -ne $electronSha256) {
            Remove-Item $package -Force
            throw "Electron $electronVersion has SHA256 $hash, expected $electronSha256 (the download was removed)."
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        New-Item -ItemType Directory -Force $folder | Out-Null
        $zip = [IO.Compression.ZipFile]::OpenRead($package)
        try {
            foreach ($name in $angleDlls) {
                $entry = $zip.Entries | Where-Object { $_.FullName -eq $name } | Select-Object -First 1
                if (-not $entry) { throw "$name is not in $package." }
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $folder $name), $true)
            }
        } finally { $zip.Dispose() }
        Remove-Item $package -Force
    }
    foreach ($name in $angleDlls) { Assert-X64Pe (Join-Path $folder $name) }
    return $folder
}

function Assert-InPayload([string]$archive, [string]$name) {
    $listing = & $tar -tzf $archive
    if (-not ($listing | Where-Object { $_ -match "(^|/)$([regex]::Escape($name))$" })) {
        throw "$name is missing from the portable payload ($archive); the build is not safe to ship."
    }
}

# Lays out what ships beside the program: $shippedDlls, sidecar\, jre\.
function New-Stage {
    Write-Step 'Collecting libmpv, vulkan-1.dll, WebView2Loader.dll, ANGLE, the sidecar and Java'
    $stage = Join-Path $stageRoot 'x64'
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Force $stage | Out-Null
    Copy-Item (Get-LibMpv) (Join-Path $stage 'libmpv-2.dll')
    Copy-Item (Get-VulkanLoader) (Join-Path $stage 'vulkan-1.dll')
    Copy-Item (Get-WebView2Loader) (Join-Path $stage 'WebView2Loader.dll')
    $angle = Get-AngleFolder
    foreach ($name in $angleDlls) { Copy-Item (Join-Path $angle $name) $stage }
    Copy-Item $SidecarHome (Join-Path $stage 'sidecar') -Recurse
    Copy-Item (Get-Jre) (Join-Path $stage 'jre') -Recurse
    # Last, as it only fits these very files: the classes every plugin loads, ready to use.
    if ((Invoke-SidecarRuntime @('archive', (Join-Path $stage 'jre'), (Join-Path $stage 'sidecar'))) -ne 0) {
        throw 'Making the class archive failed.'
    }
    return $stage
}

function Build-App {
    Write-Step "Building cloudstream ($triple)"
    Invoke-Native 'Adding the Rust target' 'rustup' @('target', 'add', $triple)
    Invoke-Native 'Compiling app_shell' 'cargo' @('build', '--release', '--target', $triple, '-p', 'app_shell')
    # The Cloudflare verification window. It loads WebView2Loader.dll (shipped beside it) and the
    # Microsoft Edge WebView2 Runtime (preinstalled on Windows 11 and most Windows 10 PCs; not shipped).
    Invoke-Native 'Compiling cloudstream-verify' 'cargo' @('build', '--release', '--target', $triple, '-p', 'cloudflare_window')
}

function New-InstallPayload([string]$stage) {
    $payload = Join-Path $stageRoot 'installer-payload'
    if (Test-Path $payload) { Remove-Item $payload -Recurse -Force }
    New-Item -ItemType Directory -Force $payload | Out-Null
    $exe = Join-Path $repoRoot "target\$triple\release\cloudstream.exe"
    if (-not (Test-Path $exe)) { throw "cloudstream.exe missing at $exe" }
    Copy-Item $exe (Join-Path $payload 'cloudstream.exe')
    Copy-Item (Join-Path $repoRoot "target\$triple\release\cloudstream-verify.exe") (Join-Path $payload 'cloudstream-verify.exe')
    foreach ($name in $shippedDlls) { Copy-Item (Join-Path $stage $name) $payload }
    foreach ($name in 'sidecar', 'jre') { Copy-Item (Join-Path $stage $name) $payload -Recurse }
    if (Test-Path (Join-Path $iconDir 'icon.ico')) {
        Copy-Item (Join-Path $iconDir 'icon.ico') (Join-Path $payload 'icon.ico')
    }
    return $payload
}

function Find-Makensis {
    $cmd = Get-Command makensis -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    foreach ($root in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
        if (-not $root) { continue }
        $candidate = Join-Path $root 'NSIS\makensis.exe'
        if (Test-Path $candidate) { return $candidate }
    }
    throw 'makensis not found. Install NSIS (https://nsis.sourceforge.io/) or choco install nsis.'
}

function Copy-Installer([string]$stage) {
    Write-Step 'Packaging the NSIS installer'
    $makensis = Find-Makensis
    $payload = New-InstallPayload $stage
    foreach ($name in @('cloudstream.exe', 'cloudstream-verify.exe', 'sidecar', 'jre') + $shippedDlls) {
        if (-not (Test-Path (Join-Path $payload $name))) { throw "$name is not in the installer payload." }
    }
    $dest = Join-Path $OutDir "CloudStream_${version}_x64-setup.exe"
    $nsi = Join-Path $PSScriptRoot 'windows_installer.nsi'
    # NSIS wants forward slashes in /D paths.
    $payloadNsis = $payload.Replace('\', '/')
    $destNsis = $dest.Replace('\', '/')
    Invoke-Native 'Compiling the installer (makensis)' $makensis @(
        "/DVERSION=$version",
        "/DPAYLOAD_DIR=$payloadNsis",
        "/DOUT_FILE=$destNsis",
        $nsi
    )
    if (-not (Test-Path $dest)) { throw "Installer was not written to $dest" }
    return $dest
}

function New-Portable([string]$stage) {
    Write-Step 'Making the single-exe portable app'
    $exe = Join-Path $repoRoot "target\$triple\release\cloudstream.exe"
    if (-not (Test-Path $exe)) { throw "cloudstream.exe missing at $exe" }
    $payloadFolder = Join-Path $stageRoot 'single-exe-x64\payload'
    if (Test-Path (Split-Path $payloadFolder)) { Remove-Item (Split-Path $payloadFolder) -Recurse -Force }
    New-Item -ItemType Directory -Force $payloadFolder | Out-Null
    Copy-Item $exe (Join-Path $payloadFolder 'cloudstream.exe')
    Copy-Item (Join-Path $repoRoot "target\$triple\release\cloudstream-verify.exe") (Join-Path $payloadFolder 'cloudstream-verify.exe')
    foreach ($name in $shippedDlls) { Copy-Item (Join-Path $stage $name) $payloadFolder }
    foreach ($name in 'sidecar', 'jre') { Copy-Item (Join-Path $stage $name) $payloadFolder -Recurse }

    $archive = Join-Path $stageRoot 'payload-x64.tar.gz'
    if (Test-Path $archive) { Remove-Item $archive }
    Invoke-Native 'Archiving the payload' $tar @('-czf', $archive, '-C', $payloadFolder, '.')

    foreach ($name in $shippedDlls + 'cloudstream.exe' + 'cloudstream-verify.exe') { Assert-InPayload $archive $name }
    $env:CS_PAYLOAD_ARCHIVE = $archive
    Invoke-Native 'Compiling the single-exe launcher' 'cargo' @('build', '--release', '--target', $triple, '-p', 'portable_launcher')

    $dest = Join-Path $OutDir "CloudStream_${version}_x64_portable.exe"
    Copy-Item (Join-Path $repoRoot "target\$triple\release\portable_launcher.exe") $dest -Force
    return $dest
}

function Find-Python {
    foreach ($candidate in @('python', 'python3')) {
        $cmd = Get-Command $candidate -ErrorAction SilentlyContinue
        if ($cmd) {
            & $cmd.Source --version *> $null
            if ($LASTEXITCODE -eq 0) { return $cmd.Source }
        }
    }
    throw 'Python 3 not found on PATH (needed for the sidecar).'
}

function Assert-SidecarFresh([string]$installDir) {
    $python = Find-Python
    $stampScript = Join-Path $PSScriptRoot 'sidecar_stamp.py'
    & $python $stampScript --verify $installDir
    if ($LASTEXITCODE -ne 0) {
        throw "Sidecar at '$installDir' is stale or incomplete. Rebuild with: powershell -File scripts\setup_sidecar.ps1 (or pack a hand-made one: scripts\sidecar_runtime.py)"
    }
}

# --- main -------------------------------------------------------------------------------------

if (-not (Test-Path (Join-Path $SidecarHome 'bin'))) {
    throw "The extension sidecar is not built at '$SidecarHome'. Run scripts\setup_sidecar.ps1 or pass -SidecarHome."
}
Assert-SidecarFresh $SidecarHome
New-Item -ItemType Directory -Force $OutDir, $cache | Out-Null

$stage = New-Stage
Build-App

$results = @()
if ($Kind -eq 'all' -or $Kind -eq 'installer') { $results += Copy-Installer $stage }
if ($Kind -eq 'all' -or $Kind -eq 'portable') { $results += New-Portable $stage }

Write-Step "Done in $(Get-Elapsed $started)"
foreach ($file in $results) {
    $item = Get-Item $file
    '{0,-52} {1,8:N1} MB  sha256 {2}' -f $item.Name, ($item.Length / 1MB), (Get-FileHash $file).Hash.Substring(0, 16) | Write-Host
}
Write-Host "Output folder: $OutDir"
Write-Host "Unsigned: the in-app updater refuses these. To sign: bash scripts/sign_release.sh <folder> (docs/RELEASING.md)."
