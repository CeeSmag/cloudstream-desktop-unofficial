#!/usr/bin/env bash
# Builds the CloudStream Linux AppImage for the CPU of this PC:
#   CloudStream-<ver>-x86_64.AppImage   on an x86_64 PC
#   CloudStream-<ver>-aarch64.AppImage  on an ARM64 PC
#
# Usage: scripts/build_release.sh [--install-deps]
#   --install-deps  install the build tools first (Debian/Ubuntu, needs root or sudo)
# Results land in ./dist (or $CS_OUT_DIR).
#
# This fork ships the Slint desktop shell (`cloudstream` from app_shell + ui_slint). The Windows files are built by
# scripts/build_release.ps1. GitHub builds all of them (.github/workflows/release.yml), on Debian 12
# so the AppImage runs on most distros.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
CACHE_DIR="$REPO_ROOT/target/bundle-cache"
STAGE_DIR="$REPO_ROOT/target/bundle-stage"
OUT_DIR="${CS_OUT_DIR:-$REPO_ROOT/dist}"
ICON_DIR="$REPO_ROOT/crates/app_shell/icons"

case "$(uname -m)" in
    x86_64)        IMAGE_ARCH=x86_64;  ADOPTIUM_ARCH=x64 ;;
    aarch64|arm64) IMAGE_ARCH=aarch64; ADOPTIUM_ARCH=aarch64 ;;
    *) echo "ERROR: unsupported CPU: $(uname -m)" >&2; exit 1 ;;
esac

step() { echo; echo "==> $*"; }
die() { echo "ERROR: $*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "'$1' is missing. Run: scripts/build_release.sh --install-deps"; }
version() {
    python3 -c "import re, pathlib; t=pathlib.Path('$REPO_ROOT/Cargo.toml').read_text(); m=re.search(r'(?m)^version\s*=\s*\"([^\"]+)\"', t); print(m.group(1) if m else '')"
}

# --- one-time tool installation ---------------------------------------------------------------------
install_deps() {
    command -v apt-get >/dev/null || die "--install-deps only knows apt (Debian/Ubuntu). Install the tools by hand."
    local SUDO=""; [ "$(id -u)" -eq 0 ] || SUDO="sudo"
    step "Installing system packages"
    $SUDO apt-get update
    # Slint: GTK3 + common X11/Wayland bits. WebKitGTK 4.1 for the Cloudflare verification helper.
    $SUDO env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        build-essential pkg-config curl ca-certificates git rsync file xz-utils unzip python3 python3-pil \
        libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-0 \
        libssl-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev \
        nasm ninja-build autoconf automake libtool hwdata libfontconfig-dev libfreetype-dev libfribidi-dev \
        libharfbuzz-dev libva-dev libdrm-dev libgbm-dev libgl-dev libegl-dev libasound2-dev libpulse-dev zlib1g-dev
    if [ ! -x /usr/lib/jvm/temurin-21/bin/javac ]; then
        step "Installing JDK 21 (compiles the Kotlin sidecar)"
        local url
        url=$(curl -fsSL "https://api.adoptium.net/v3/assets/latest/21/hotspot?architecture=$ADOPTIUM_ARCH&image_type=jdk&os=linux" \
            | python3 -c "import sys, json; print(json.load(sys.stdin)[0]['binary']['package']['link'])")
        $SUDO mkdir -p /usr/lib/jvm/temurin-21
        curl -fsSL "$url" | $SUDO tar -xz -C /usr/lib/jvm/temurin-21 --strip-components=1
    fi
    if ! command -v rustup >/dev/null && ! command -v cargo >/dev/null; then
        step "Installing Rust"
        curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
    fi
    echo; echo "Tools are installed. Run the script again without --install-deps."
}

for arg in "$@"; do
    case "$arg" in
        --install-deps) install_deps; exit 0 ;;
        -h|--help) sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown argument: $arg" ;;
    esac
done

# --- build ----------------------------------------------------------------------------------------
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
need cargo; need python3; need curl; need git
VERSION="$(version)"
[ -n "$VERSION" ] || die "Could not read workspace version from Cargo.toml."
mkdir -p "$CACHE_DIR" "$STAGE_DIR" "$OUT_DIR"
STARTED=$(date +%s)

# The Kotlin extension sidecar (a JVM program).
SIDECAR_DIST="$CACHE_DIR/cs-sidecar-dist"
# Records which sidecar sources the cached build was made from.
SIDECAR_STAMP="$CACHE_DIR/cs-sidecar-dist.stamp"

# A fingerprint of everything the sidecar build reads from this repository: our Gradle modules, the overlay
# and the scripts that prepare the pinned checkout (working tree, so uncommitted edits count; Gradle's own
# caches are left out).
sidecar_sources_stamp() {
    (
        cd "$REPO_ROOT"
        find sidecar scripts/prepare_sidecar_repo.sh scripts/patch_extension_loader.py scripts/sidecar_runtime.py -type f \
            -not -path '*/.gradle/*' -not -path '*/build/*' -print0 \
            | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1
    )
}

run_gradle_sidecar() {
    local repo="$1"
    local jdk="$2"
    local max_attempts=3
    local retry_delay=10
    local http_timeout_ms=60000
    local attempt=1
    local extra_args=()

    # CI containers occasionally hit transient Google Maven / Gradle Plugin Portal timeouts
    # or dual-stack IPv6 stalls; retry with --refresh-dependencies so negative cache entries
    # from a failed attempt are bypassed, and keep --stacktrace so any failure logs its cause.
    while [ "$attempt" -le "$max_attempts" ]; do
        if [ "$attempt" -eq "$max_attempts" ]; then
            # Gradle swallows repository HTTP status codes inside UnknownPluginException
            # unless --info is enabled; turn it on for the final attempt only.
            extra_args=(--refresh-dependencies --info)
        elif [ "$attempt" -gt 1 ]; then
            extra_args=(--refresh-dependencies)
        fi
        if (
            cd "$repo"
            chmod +x ./gradlew
            JAVA_HOME="$jdk" \
            GRADLE_OPTS="-Djava.net.preferIPv4Stack=true" \
            ./gradlew --no-daemon --stacktrace \
                -Dorg.gradle.jvmargs="-Xmx4G -Dfile.encoding=UTF-8 -Djava.net.preferIPv4Stack=true" \
                -Dorg.gradle.internal.http.connectionTimeout="$http_timeout_ms" \
                -Dorg.gradle.internal.http.socketTimeout="$http_timeout_ms" \
                ${extra_args[@]+"${extra_args[@]}"} \
                :cs-sidecar:installDist
        ); then
            return 0
        fi
        if [ "$attempt" -eq "$max_attempts" ]; then
            die "Gradle sidecar build failed after $max_attempts attempts."
        fi
        local wait_seconds=$((attempt * retry_delay))
        echo "Gradle sidecar build failed on attempt $attempt/$max_attempts; retrying in ${wait_seconds}s with --refresh-dependencies..." >&2
        sleep "$wait_seconds"
        attempt=$((attempt + 1))
    done
}

ensure_sidecar() {
    local stamp
    stamp="$(sidecar_sources_stamp)"
    if [ -f "$SIDECAR_DIST/bin/cs-sidecar" ] && [ "$(cat "$SIDECAR_STAMP" 2>/dev/null)" = "$stamp" ]; then
        return
    fi
    step "Building the extension sidecar (its sources changed since the cached build)"
    local repo="$CACHE_DIR/sidecar-repo"
    "$REPO_ROOT/scripts/prepare_sidecar_repo.sh" "$repo"
    local jdk="${JAVA_HOME:-}"
    if [ -z "$jdk" ] || [ ! -x "$jdk/bin/javac" ]; then
        for d in /usr/lib/jvm/temurin-21 /usr/lib/jvm/java-21-openjdk-amd64 /usr/lib/jvm/java-21-openjdk-arm64 /usr/lib/jvm/java-21-openjdk; do
            [ -x "$d/bin/javac" ] && jdk="$d" && break
        done
    fi
    [ -x "${jdk:-/nonexistent}/bin/javac" ] || die "JDK 21 not found (set JAVA_HOME)."
    run_gradle_sidecar "$repo" "$jdk"
    rm -rf "$SIDECAR_DIST"
    cp -Rf "$repo/cs-sidecar/build/install/cs-sidecar" "$SIDECAR_DIST"
    python3 "$REPO_ROOT/scripts/sidecar_runtime.py" pack "$jdk" "$SIDECAR_DIST"
    chmod +x "$SIDECAR_DIST/bin/cs-sidecar"
    printf '%s\n' "$stamp" > "$SIDECAR_STAMP"
}

# The Java runtime that ships inside the AppImage. Prints the folder. Linked from a JDK 21 of this PC with only
# the parts a sidecar uses; without such a JDK the whole Temurin 21 JRE is downloaded, once.
get_jre() {
    local folder="$CACHE_DIR/java-runtime" result=0
    python3 "$REPO_ROOT/scripts/sidecar_runtime.py" java "$SIDECAR_DIST" "$folder" >&2 || result=$?
    if [ "$result" -eq 0 ]; then echo "$folder"; return; fi
    [ "$result" -eq 3 ] || die "making the Java runtime failed."
    echo "Shipping the whole Temurin runtime instead: about 75 MB more on disk." >&2
    folder="$CACHE_DIR/jre-linux-$ADOPTIUM_ARCH"
    if [ ! -f "$folder/bin/java" ]; then
        step "Java runtime (Temurin 21, $ADOPTIUM_ARCH)" >&2
        local url file unpacked="$CACHE_DIR/jre-unpacked"
        url=$(curl -fsSL "https://api.adoptium.net/v3/assets/latest/21/hotspot?architecture=$ADOPTIUM_ARCH&image_type=jre&os=linux" \
            | python3 -c "import sys, json; print(json.load(sys.stdin)[0]['binary']['package']['link'])")
        file="$CACHE_DIR/$(basename "$url")"
        [ -f "$file" ] || { curl -fL --progress-bar -o "$file.part" "$url" >&2; mv "$file.part" "$file"; }
        rm -rf "$unpacked"; mkdir -p "$unpacked"
        tar -xzf "$file" -C "$unpacked"
        rm -rf "$folder"
        mv "$(find "$unpacked" -mindepth 1 -maxdepth 1 -type d | head -n 1)" "$folder"
        rm -rf "$unpacked"
    fi
    echo "$folder"
}

# The video player; built again when its script or this system's OpenSSL changed.
MPV_BUILD="$CACHE_DIR/libmpv"
ensure_libmpv() {
    local stamp
    stamp="$(sha256sum < "$REPO_ROOT/scripts/build_libmpv.sh" | cut -d' ' -f1) $(pkg-config --modversion openssl)"
    if [ -f "$MPV_BUILD/libmpv.so.2" ] && [ "$(cat "$MPV_BUILD/stamp" 2>/dev/null)" = "$stamp" ]; then return; fi
    step "Building the video player"
    rm -f "$MPV_BUILD/stamp"
    "$REPO_ROOT/scripts/build_libmpv.sh" "$MPV_BUILD"
    printf '%s\n' "$stamp" > "$MPV_BUILD/stamp"
}

ensure_sidecar
ensure_libmpv

step "Compiling app_shell (cloudstream) and the Cloudflare helper (cloudstream-verify)"
(cd "$REPO_ROOT" && cargo build --release -p app_shell -p cloudflare_window)

JRE="$(get_jre)"

APPDIR="$STAGE_DIR/CloudStream-$IMAGE_ARCH.AppDir"
ICONS="$STAGE_DIR/icons"
mkdir -p "$ICONS"
[ -f "$ICON_DIR/icon.png" ] || die "Missing $ICON_DIR/icon.png"
python3 - "$ICON_DIR/icon.png" "$ICONS" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert('RGBA')
for size, name in ((32, '32x32'), (128, '128x128'), (256, '256x256'), (512, 'icon')):
    im.resize((size, size), Image.Resampling.LANCZOS).save(f'{sys.argv[2]}/{name}.png')
PY

step "Staging the AppDir"
rm -rf "$APPDIR"; mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib"
cp "$REPO_ROOT/target/release/cloudstream" "$APPDIR/usr/bin/cloudstream"
strip "$APPDIR/usr/bin/cloudstream" 2>/dev/null || true
# The Cloudflare verification window. It uses the system's WebKitGTK 4.1 (not bundled: WebKit's
# helper processes have fixed install paths); without it, such sites show "could not be verified".
cp "$REPO_ROOT/target/release/cloudstream-verify" "$APPDIR/usr/bin/cloudstream-verify"
strip "$APPDIR/usr/bin/cloudstream-verify" 2>/dev/null || true
cp -Rf "$SIDECAR_DIST" "$APPDIR/usr/bin/sidecar"
chmod +x "$APPDIR/usr/bin/sidecar/bin/cs-sidecar"
cp -Rf "$JRE" "$APPDIR/usr/jre"
ln -s ../jre "$APPDIR/usr/bin/jre"
# A system monitor names a process after the file it was started as, and a symlink keeps its own name:
# start the plugin JVM through "cloudstream-jvm" so every CloudStream process starts with "cloudstream"
# (the WebKit processes of the verification window keep WebKit's fixed names, under cloudstream-verify).
ln -s java "$APPDIR/usr/jre/bin/cloudstream-jvm"
# The start script must keep the literal text $JAVA_HOME (it expands when the sidecar starts), hence \$.
sed -i "s|\\\$JAVA_HOME/bin/java|\$JAVA_HOME/bin/cloudstream-jvm|" "$APPDIR/usr/bin/sidecar/bin/cs-sidecar"
grep -q 'bin/cloudstream-jvm' "$APPDIR/usr/bin/sidecar/bin/cs-sidecar" || die "the sidecar start script does not name the JVM as expected."
# Last, as it only fits these very files: the classes every plugin loads, ready to use.
python3 "$REPO_ROOT/scripts/sidecar_runtime.py" archive "$APPDIR/usr/jre" "$APPDIR/usr/bin/sidecar"
# The video player in its own folder, NOT on LD_LIBRARY_PATH: the app finds it through CS_LIBMPV_PATH, and the
# system's libmpv, its way out when this one cannot load, only when this one is out of the loader's search path.
mkdir -p "$APPDIR/usr/lib/mpv"
cp "$MPV_BUILD/libmpv.so.2" "$MPV_BUILD/sources.txt" "$APPDIR/usr/lib/mpv/"
cp -R "$MPV_BUILD/licences" "$APPDIR/usr/lib/mpv/licences"
cp -R "$MPV_BUILD/spare" "$APPDIR/usr/lib/spare"
# On X11 the window (winit, `x11/xdisplay.rs`) opens the libraries for pointer, touch and keyboard when it starts,
# and the app ends at once when one is missing. Most desktops have all of them, small ones do not. They go along here,
# with what they need in turn, as spares as well: see AppRun below. In each line: the library, its package, and the
# one whose absence counts when that is another. libxkbcommon-x11 writes into libxkbcommon's own data, so it goes
# with the one it was built with only: beside a newer one the app crashes (Arch, Fedora and openSUSE did).
while read -r name package missing; do
    folder="$APPDIR/usr/lib/spare/${missing:-$name}"
    file="$(PATH="$PATH:/usr/sbin:/sbin" ldconfig -p \
        | awk -v name="$name" '$1 == name && $2 ~ /x86-64|AArch64/ && !found { print $NF; found = 1 }')"
    [ -f "$file" ] || die "$name not found on this system. Run: scripts/build_release.sh --install-deps"
    mkdir -p "$folder"
    cp -L "$file" "$folder/$name"
    if [ -f "/usr/share/doc/$package/copyright" ]; then
        cp "/usr/share/doc/$package/copyright" "$folder/$package.copyright"
    fi
done <<< "libXcursor.so.1 libxcursor1
libXrender.so.1 libxrender1
libXfixes.so.3 libxfixes3
libXi.so.6 libxi6
libXext.so.6 libxext6
libX11-xcb.so.1 libx11-xcb1
libxkbcommon.so.0 libxkbcommon0 libxkbcommon-x11.so.0
libxkbcommon-x11.so.0 libxkbcommon-x11-0
libxcb-xkb.so.1 libxcb-xkb1"

cp "$ICONS/256x256.png" "$APPDIR/CloudStream.png"
cp "$ICONS/256x256.png" "$APPDIR/.DirIcon"
mkdir -p "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/256x256/apps" "$APPDIR/usr/share/metainfo"
cp "$ICONS/256x256.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/CloudStream.png"
cp "$ICONS/256x256.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/com.cloudstream.desktop.png"
# One .desktop file at the top, no more: the AppImage rules say so, and the AppImage catalog refuses two.
cat > "$APPDIR/CloudStream.desktop" <<EOF
[Desktop Entry]
Name=CloudStream
Comment=CloudStream desktop streaming application
Exec=cloudstream
Icon=CloudStream
Terminal=false
Type=Application
Categories=AudioVideo;Video;Player;
StartupWMClass=CloudStream
X-AppImage-Version=${VERSION}
X-AppImage-Name=CloudStream
EOF
cp "$APPDIR/CloudStream.desktop" "$APPDIR/usr/share/applications/CloudStream.desktop"
cp "$APPDIR/CloudStream.desktop" "$APPDIR/usr/share/applications/com.cloudstream.desktop.desktop"
cat > "$APPDIR/usr/share/metainfo/com.cloudstream.desktop.metainfo.xml" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>com.cloudstream.desktop</id>
  <name>CloudStream</name>
  <summary>CloudStream desktop streaming application</summary>
  <metadata_license>CC0-1.0</metadata_license>
  <project_license>GPL-3.0-only</project_license>
  <url type="homepage">https://github.com/CeeSmag/cloudstream-desktop-unofficial</url>
  <description>
    <p>CloudStream is a fast and responsive desktop streaming application with universal extension support.</p>
  </description>
  <developer id="com.cloudstream">
    <name>CloudStream Team</name>
  </developer>
  <launchable type="desktop-id">com.cloudstream.desktop.desktop</launchable>
  <provides>
    <id>CloudStream.desktop</id>
  </provides>
  <content_rating type="oars-1.1" />
  <releases>
    <release version="${VERSION}" date="$(date +%Y-%m-%d)"/>
  </releases>
</component>
EOF
cp "$APPDIR/usr/share/metainfo/com.cloudstream.desktop.metainfo.xml" "$APPDIR/usr/share/metainfo/com.cloudstream.desktop.appdata.xml"
cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
set -e
APPDIR="${APPDIR:-$(dirname "$(readlink -f "$0")")}"
# libmpv requires LC_NUMERIC=C to initialize floating point timers/codecs properly
export LC_NUMERIC=C
export PATH="$APPDIR/usr/bin:$APPDIR/usr/jre/bin:$PATH"
export LD_LIBRARY_PATH="$APPDIR/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export CS_SIDECAR_HOME="$APPDIR/usr/bin/sidecar"
export CS_SIDECAR_JAVA_HOME="$APPDIR/usr/jre"
# What the player and the window need and nearly every desktop has. Only what this one lacks is added, for the system's own
# fits its graphics driver better.
for spare in "$APPDIR"/usr/lib/spare/*/; do
    name="$(basename "$spare")"
    if ! PATH="$PATH:/usr/sbin:/sbin" ldconfig -p 2>/dev/null | grep -q "^[[:space:]]*$name (libc6,\(x86-64\|AArch64\)"; then
        LD_LIBRARY_PATH="$LD_LIBRARY_PATH:${spare%/}"
    fi
done
# The bundled libmpv goes first; the app falls back to the system's when this file is absent.
if [ -f "$APPDIR/usr/lib/mpv/libmpv.so.2" ]; then
    export CS_LIBMPV_PATH="$APPDIR/usr/lib/mpv/libmpv.so.2"
fi
exec "$APPDIR/usr/bin/cloudstream" "$@"
EOF
chmod +x "$APPDIR/AppRun"
chmod -R a+rX "$APPDIR"

step "Packing the AppImage"
TOOL="$CACHE_DIR/appimagetool-$(uname -m)"
if [ ! -f "$TOOL" ]; then
    curl -fL --progress-bar -o "$TOOL.part" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$(uname -m).AppImage"
    mv "$TOOL.part" "$TOOL"; chmod +x "$TOOL"
fi
OUT="$OUT_DIR/CloudStream-${VERSION}-${IMAGE_ARCH}.AppImage"
rm -f "$OUT"
# --appimage-extract-and-run: containers and CI runners have no FUSE.
ARCH="$IMAGE_ARCH" VERSION="$VERSION" "$TOOL" --appimage-extract-and-run "$APPDIR" "$OUT"

step "Done in $(( $(date +%s) - STARTED )) s"
ls -lh "$OUT"
echo "Unsigned: the in-app updater refuses it. To sign: scripts/sign_release.sh <folder> (docs/RELEASING.md)."
