#!/usr/bin/env bash
# Builds the video player the AppImage ships: libmpv with FFmpeg and its other parts inside one file.
#
# Usage: scripts/build_libmpv.sh <output folder>
#
# A distribution's own libmpv cannot be shipped: Debian 12's needs 226 other libraries (speech, discs,
# encoders), about 90 MB more in the AppImage, and without them it loads on Debian 12 only. This one has the
# parts the app uses, and needs from the system only what every desktop has (ALLOWED below). It can decode
# everything FFmpeg can by itself; what is left out are encoders, filters, devices, discs and scripts.
#
# The output folder gets libmpv.so.2, spare/<name>/<name> (libraries a few systems lack; AppRun adds one
# only where it is missing), sources.txt (what it was made of) and licences/, which go along with it.
#
# Every source is pinned to a commit, which git checks. For an update put the new tag and its commit into
# SOURCES: git ls-remote <url> 'refs/tags/<tag>^{}'. FFmpeg and libxml2 read what strangers send: look for
# new versions of them before every release.
set -euo pipefail

SOURCES="
meson           1.13.1            e23266bd72b9b7e722ca0af59d6b6bd05e9177af https://github.com/mesonbuild/meson.git
nv-codec-headers n13.1.15.0       0a6fba9a2820628b8103464f4c8753ee05838baa https://github.com/FFmpeg/nv-codec-headers.git
libxml2         v2.15.4           96498992efa48d52b0e8b83058bd88dbdaf153c1 https://gitlab.gnome.org/GNOME/libxml2.git
dav1d           1.6.0             fea5342874fecce9020b0580073962b1e4999b15 https://code.videolan.org/videolan/dav1d.git
libunibreak     libunibreak_8_0_1 ff24f284a567a006c183b3507b6c650d6ec68b94 https://github.com/adah1972/libunibreak.git
libass          0.17.5            4a05d8127f525943ebf45fdc6497c9e665947f0d https://github.com/libass/libass.git
libdrm          libdrm-2.4.134    e984d448b8b17aab853369e6c203e53719f46de1 https://gitlab.freedesktop.org/mesa/libdrm.git
libdisplay-info 0.2.0             66b802d05b374cd8f388dc6ad1e7ae4f08cb3300 https://gitlab.freedesktop.org/emersion/libdisplay-info.git
ffmpeg          n8.1.4            b591b1fc0f69af869a2462963b96ef8aeeb456b6 https://github.com/FFmpeg/FFmpeg.git
libplacebo      v7.387.0          275f7dea27924cdd34ab2e6c20e448b6bc4fab65 https://github.com/haasn/libplacebo.git
mpv             v0.42.0           b0841e8c4d156b8403dc1876c4cbd9011eb583f3 https://github.com/mpv-player/mpv.git
"
# What the finished player may ask the system for: the C library, fonts, graphics and sound.
ALLOWED="libc.so.6 libm.so.6 libdl.so.2 libpthread.so.0 ld-linux-x86-64.so.2 ld-linux-aarch64.so.1 libgcc_s.so.1
libstdc++.so.6 libz.so.1 libfontconfig.so.1 libfreetype.so.6 libfribidi.so.0 libharfbuzz.so.0 libEGL.so.1
libgbm.so.1 libasound.so.2 libpulse.so.0 libva.so.2 libva-drm.so.2"
# Of these, the ones a desktop may lack although nothing else is wrong with it.
SPARE="libva.so.2 libva-drm.so.2"

step() { echo; echo "==> $*"; }
die() { echo "ERROR: $*" >&2; exit 1; }

[ $# -eq 1 ] || die "usage: scripts/build_libmpv.sh <output folder>"
mkdir -p "$1"
OUT="$(cd "$1" && pwd)"
WORK="$OUT/work"
PREFIX="$WORK/prefix"
LOG="$WORK/build.log"
JOBS="${CARGO_BUILD_JOBS:-$(nproc)}"
MESON="$WORK/meson/meson.py"

for tool in git gcc g++ nasm ninja pkg-config autoreconf libtoolize python3 strip readelf ldd; do
    command -v "$tool" >/dev/null 2>&1 || die "'$tool' is missing. Run: scripts/build_release.sh --install-deps"
done

# Runs a command quietly; shows the end of its output when it fails.
quietly() {
    "$@" >"$LOG" 2>&1 || { tail -n 40 "$LOG" >&2; die "failed: $*"; }
}

# fetch <name> <commit> <url>: exactly that commit, with its submodules.
fetch() {
    git init -q "$WORK/$1"
    git -C "$WORK/$1" fetch -q --depth 1 "$3" "$2"
    git -C "$WORK/$1" -c advice.detachedHead=false checkout -q FETCH_HEAD
    [ "$(git -C "$WORK/$1" rev-parse HEAD)" = "$2" ] || die "$1 is not the pinned commit."
    git -C "$WORK/$1" submodule --quiet update --init --recursive --depth 1
}

keep_licences() {
    mkdir -p "$OUT/licences/$1"
    find "$WORK/$1" -maxdepth 1 -type f \( -iname 'copying*' -o -iname 'licen[cs]e*' -o -iname 'copyright*' \) \
        -exec cp {} "$OUT/licences/$1/" \;
    # These two have theirs at the head of their files only.
    case "$1" in
        libdrm) cp "$WORK/$1/xf86drm.h" "$WORK/$1/xf86drmMode.h" "$OUT/licences/$1/" ;;
        nv-codec-headers) cp "$WORK/$1/include/ffnvcodec/dynlink_nvcuvid.h" "$OUT/licences/$1/" ;;
    esac
    [ -n "$(ls -A "$OUT/licences/$1")" ] || die "no licence found for $1."
}

fetch_all() {
    local name tag commit url
    : > "$OUT/sources.txt"
    while read -r name tag commit url; do
        [ -n "$name" ] || continue
        fetch "$name" "$commit" "$url" || die "could not fetch $name."
        [ "$name" = meson ] && continue
        echo "$name $tag $commit $url" >> "$OUT/sources.txt"
        keep_licences "$name"
    done <<< "$SOURCES"
    for name in libssl-dev libva2; do
        [ -f "/usr/share/doc/$name/copyright" ] || continue
        mkdir -p "$OUT/licences/$name"
        cp "/usr/share/doc/$name/copyright" "$OUT/licences/$name/"
    done
    echo "Built by scripts/build_libmpv.sh of CloudStream RS with OpenSSL $(pkg-config --modversion openssl)." >> "$OUT/sources.txt"
}

# with_meson <name> <options...>
with_meson() {
    local name="$1"; shift
    quietly python3 "$MESON" setup "$WORK/$name/out" "$WORK/$name" --prefix="$PREFIX" --libdir=lib \
        --buildtype=release --wrap-mode=nofallback "$@"
    quietly ninja -C "$WORK/$name/out" -j "$JOBS" install
}

build_small_parts() {
    step "Small parts: libxml2, dav1d, libunibreak, libass, libdrm, libdisplay-info"
    quietly make -C "$WORK/nv-codec-headers" PREFIX="$PREFIX" install
    # OpenSSL comes from the system the package is built on, so its security updates do too.
    local folder name
    folder="$(pkg-config --variable=libdir openssl)"
    if [ -f "$folder/libssl.a" ]; then
        cp "$folder/libssl.a" "$folder/libcrypto.a" "$PREFIX/lib/"
        for name in openssl libssl libcrypto; do
            sed "s|^libdir=.*|libdir=$PREFIX/lib|" "$folder/pkgconfig/$name.pc" > "$PREFIX/lib/pkgconfig/$name.pc"
        done
    fi
    with_meson libxml2 -Ddefault_library=static -Dminimum=true -Dpush=enabled
    with_meson dav1d -Ddefault_library=static -Denable_tools=false -Denable_tests=false
    (cd "$WORK/libunibreak" && quietly autoreconf -fi &&
        quietly ./configure --prefix="$PREFIX" --libdir="$PREFIX/lib" --disable-shared --with-pic &&
        quietly make -j "$JOBS" install)
    with_meson libass -Ddefault_library=static -Dlibunibreak=enabled -Dfontconfig=enabled
    # Ubuntu 22.04's own lacks functions that mpv calls, and a player with one missing does not load.
    with_meson libdrm -Ddefault_library=static -Dintel=disabled -Dradeon=disabled -Damdgpu=disabled \
        -Dnouveau=disabled -Dvmwgfx=disabled -Dcairo-tests=disabled -Dman-pages=disabled -Dvalgrind=disabled \
        -Dtests=false
    with_meson libdisplay-info -Ddefault_library=static
}

build_ffmpeg() {
    step "FFmpeg"
    (cd "$WORK/ffmpeg" && quietly ./configure --prefix="$PREFIX" --enable-static --disable-shared --enable-pic \
        --enable-gpl --enable-version3 --disable-programs --disable-doc --disable-debug --disable-avdevice \
        --disable-encoders --disable-muxers --disable-devices --disable-filters \
        --enable-filter=null,anull,copy,acopy,format,aformat,scale,aresample,buffer,buffersink,abuffer,abuffersink \
        --disable-autodetect --enable-zlib --enable-openssl --enable-libxml2 --enable-libdav1d \
        --enable-libdrm --enable-vaapi --enable-ffnvcodec --enable-nvdec --enable-cuvid \
        --pkg-config="$PKG_CONFIG" &&
        quietly make -j "$JOBS" install)
}

build_mpv() {
    step "libplacebo and mpv"
    with_meson libplacebo -Ddefault_library=static -Dvulkan=disabled -Dd3d11=disabled -Dglslang=disabled \
        -Dshaderc=disabled -Dlcms=disabled -Dlibdovi=disabled -Dxxhash=disabled -Dunwind=disabled \
        -Ddemos=false -Dtests=false
    # It has C++ inside and does not say so; mpv is linked as C.
    sed -i 's/^Libs:.*/& -lstdc++/' "$PREFIX/lib/pkgconfig/libplacebo.pc"
    # --exclude-libs and -Bsymbolic: the parts inside are seen by nobody else, and use each other rather
    # than another FFmpeg that happens to be in the process. -z defs: a missing part fails the build here,
    # not the player on a viewer's PC.
    with_meson mpv -Ddefault_library=shared -Dauto_features=disabled -Dcplayer=false \
        -Dlibmpv=true -Dgpl=true -Dgl=enabled -Dplain-gl=enabled -Degl=enabled -Ddrm=enabled -Dgbm=enabled \
        -Dvaapi=enabled -Dvaapi-drm=enabled -Dcuda-hwaccel=enabled -Dcuda-interop=enabled -Dalsa=enabled \
        -Dpulse=enabled -Diconv=enabled -Dzlib=enabled \
        -Db_lundef=true "-Dc_link_args=-Wl,-Bsymbolic -Wl,--exclude-libs,ALL -Wl,-z,defs"
}

# Stops when the player needs anything from the system that a desktop may not have.
check_needs() {
    local needed name bad=""
    needed="$(readelf -d "$OUT/libmpv.so.2" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p')"
    for name in $needed; do
        case " $(echo "$ALLOWED" | tr '\n' ' ') " in *" $name "*) ;; *) bad="$bad $name" ;; esac
    done
    echo "It needs from the system: $(echo "$needed" | tr '\n' ' ')"
    [ -z "$bad" ] && return
    [ -z "${CI:-}" ] || die "the player would need$bad from the system, which not every desktop has."
    echo "WARNING: this player also needs$bad: it works on systems like this one only. Releases are built on Debian 12." >&2
}

copy_spare() {
    local name file
    for name in $SPARE; do
        file="$(ldd "$OUT/libmpv.so.2" | awk -v name="$name" '$1 == name { print $3 }')"
        [ -f "$file" ] || die "$name not found on this system."
        mkdir -p "$OUT/spare/$name"
        cp -L "$file" "$OUT/spare/$name/$name"
    done
}

rm -rf "$WORK" "$OUT/spare" "$OUT/licences" "$OUT/libmpv.so.2"
mkdir -p "$PREFIX/lib/pkgconfig"
export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig"
export CFLAGS="-O2 -fPIC" CXXFLAGS="-O2 -fPIC" LDFLAGS="-L$PREFIX/lib"
# Our parts are static libraries: whoever links one also needs what it needs itself. The system's are not
# linked in, for they come as shared ones and the linker prefers those.
printf '#!/bin/sh\nexec %s --static "$@"\n' "$(command -v pkg-config)" > "$WORK/pkg-config"
chmod +x "$WORK/pkg-config"
export PKG_CONFIG="$WORK/pkg-config"
step "Fetching the player's sources"
fetch_all
build_small_parts
build_ffmpeg
build_mpv
cp -L "$PREFIX/lib/libmpv.so.2" "$OUT/libmpv.so.2"
strip --strip-unneeded "$OUT/libmpv.so.2"
check_needs
copy_spare
rm -rf "$WORK"
step "The player is ready"
ls -lh "$OUT/libmpv.so.2"
