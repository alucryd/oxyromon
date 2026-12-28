#!/bin/sh
# Cross-build ORE cores for Windows x86_64 on Linux with MinGW, as the Windows
# job of .github/workflows/ore_cores.yml does, against this checkout's libsmelt:
#   ./ore_cores_windows.sh <core>...
# The cores are the checkouts next to oxyromon (CORES_DIR, default ..), built
# in place; the DLLs go to OUT (default target/ore-cores-windows). Needs
# Ubuntu's mingw-w64, whose posix-threads compilers it calls, and rustup's
# x86_64-pc-windows-gnu target. Cemu, PPSSPP and Vita3K are built with MSVC and
# RPCS3 with llvm-mingw, in the workflow only.
set -eu

[ $# -gt 0 ] || { sed -n '4p' "$0" >&2; exit 1; }

OXYROMON=$(cd "$(dirname "$0")" && pwd)
CORES_DIR=$(cd "${CORES_DIR:-$OXYROMON/..}" && pwd)
OUT=${OUT:-$OXYROMON/target/ore-cores-windows}
SMELT_DIR="$OXYROMON/crates/smelt-rs"
JOBS=$(nproc)
P=x86_64-w64-mingw32

mkdir -p "$OUT"
# At a fixed place, as the build trees remember it
TOOLS="$OXYROMON/target/ore-cores-windows-tools"
mkdir -p "$TOOLS"

# Azahar and PCEE2's dependencies call the tools by the names MXE, the
# buildbot's toolchain, gives them
for tool in gcc g++ c++ cpp gcc-ar; do
    ln -sf "$(command -v $P-$tool-posix)" "$TOOLS/$P.static-$tool"
done
for tool in ar ranlib nm ld strip windres dlltool objcopy objdump; do
    ln -sf "$(command -v $P-$tool)" "$TOOLS/$P.static-$tool"
done
cat > "$TOOLS/$P.static-cmake" <<EOF
#!/bin/sh
case "\$1" in
    --build|--install|-E|-P) exec cmake "\$@" ;;
    *) exec cmake -DCMAKE_TOOLCHAIN_FILE="$TOOLS/toolchain.cmake" "\$@" ;;
esac
EOF
chmod +x "$TOOLS/$P.static-cmake"
PATH="$TOOLS:$PATH"

# pkg-config finds the target's libraries, not the Linux ones installed here
export PKG_CONFIG_LIBDIR="/usr/$P/lib/pkgconfig"

# -static: no libgcc, libstdc++ or libwinpthread DLL beside the core
cat > "$TOOLS/toolchain.cmake" <<EOF
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR x86_64)
set(CMAKE_C_COMPILER $P-gcc-posix)
set(CMAKE_CXX_COMPILER $P-g++-posix)
set(CMAKE_RC_COMPILER $P-windres)
set(CMAKE_FIND_ROOT_PATH /usr/$P \$ENV{DEPS})
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)
set(BUILD_SHARED_LIBS OFF CACHE BOOL "")
set(CMAKE_EXE_LINKER_FLAGS_INIT -static)
set(CMAKE_SHARED_LINKER_FLAGS_INIT -static)
set(CMAKE_MODULE_LINKER_FLAGS_INIT -static)
EOF

# keep <dll>: checks a core and copies it to OUT. libsmelt's strings tell it is
# in there, as some cores are stripped; the only DLLs a core may need are
# Windows' own, none of the compiler's
keep() {
    grep -qa 'smelt panicked' "$1" || { echo "$1: no ORE reader" >&2; exit 1; }
    if $P-objdump -p "$1" | grep -iE 'DLL Name: (lib|zlib)'; then
        echo "$1: needs DLLs Windows does not have" >&2
        exit 1
    fi
    cp "$1" "$OUT/"
}

# make does not track its flags, so these start clean.
# make_core <dir> [make flags...]
make_core() {
    dir=$1
    shift
    make -C "$dir" clean platform=win "$@"
    make -C "$dir" -j"$JOBS" platform=win CC=$P-gcc-posix \
        CXX="$P-g++-posix -static" AR=$P-ar RANLIB=$P-ranlib \
        WINDRES=$P-windres SMELT_DIR="$SMELT_DIR" "$@"
}

# cmake_core <dir> <target> [cmake flags...]
cmake_core() {
    dir=$1
    target=$2
    shift 2
    $P.static-cmake -S "$dir" -B "$dir/build-windows" -G Ninja \
        -DCMAKE_BUILD_TYPE=Release -DORE=ON -DSMELT_DIR="$SMELT_DIR" "$@"
    cmake --build "$dir/build-windows" --target "$target" -j "$JOBS"
}

cargo build --release --target x86_64-pc-windows-gnu --manifest-path "$SMELT_DIR/Cargo.toml"

for core in "$@"; do
    # The toolchain file searches it: PCEE2's alone
    unset DEPS
    case "$core" in
    beetle-psx)
        dir="$CORES_DIR/beetle-psx-libretro"
        make_core "$dir" HAVE_ORE=1
        keep "$dir/mednafen_psx_libretro.dll"
        make_core "$dir" HAVE_ORE=1 HAVE_HW=1
        keep "$dir/mednafen_psx_hw_libretro.dll"
        ;;
    parallel-ps2)
        make_core "$CORES_DIR/parallel-ps2" HAVE_ORE=1
        keep "$CORES_DIR/parallel-ps2/pcsx2_libretro.dll"
        ;;
    pcee2)
        # As pcee2's own MinGW build, its dependencies built once
        dir="$CORES_DIR/pcee2-libretro"
        export DEPS="$dir/deps-windows"
        # They are built under the current directory
        [ -d "$DEPS" ] || (
            mkdir -p "$dir/build-windows-deps"
            cd "$dir/build-windows-deps"
            CMAKE=$P.static-cmake HOST=$P.static PCEE2_SDL_STATIC=1 \
                bash "$dir/pcee2-libretro/scripts/build-deps-linux.sh" "$DEPS"
        )
        cmake_core "$dir" pcee2_libretro \
            -DENABLE_LIBRETRO=ON -DENABLE_QT_UI=OFF -DENABLE_TESTS=OFF \
            -DDISABLE_ADVANCE_SIMD=ON -DSHADERC_STATIC=ON \
            -DCMAKE_PREFIX_PATH="$DEPS" \
            -DSHADERC_LIBRARY="$DEPS/lib/libshaderc_combined.a"
        keep "$dir/build-windows/bin/pcee2_libretro.dll"
        ;;
    dolphin)
        cmake_core "$CORES_DIR/dolphin" all -DLIBRETRO=ON
        keep "$CORES_DIR/dolphin/build-windows/Binaries/dolphin_libretro.dll"
        ;;
    mesen)
        make_core "$CORES_DIR/Mesen/Libretro" ORE=1
        keep "$CORES_DIR/Mesen/Libretro/mesen_libretro.dll"
        ;;
    mesen-s)
        make_core "$CORES_DIR/Mesen-S/Libretro" ORE=1
        keep "$CORES_DIR/Mesen-S/Libretro/mesen-s_libretro.dll"
        ;;
    sameboy)
        make_core "$CORES_DIR/SameBoy/libretro" ORE=1
        keep "$CORES_DIR/SameBoy/libretro/sameboy_libretro.dll"
        ;;
    mgba)
        cmake_core "$CORES_DIR/mgba" mgba_libretro -DLIBMGBA_ONLY=ON -DBUILD_LIBRETRO=ON
        keep "$CORES_DIR/mgba/build-windows/mgba_libretro.dll"
        ;;
    melonds-ds)
        # LTO off as its own Windows build has it, for GCC
        cmake_core "$CORES_DIR/melonds-ds" melondsds_libretro -Wno-deprecated \
            -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DENABLE_LTO_RELEASE=OFF
        keep "$CORES_DIR/melonds-ds/build-windows/src/libretro/melondsds_libretro.dll"
        ;;
    azahar)
        # Its file_util.cpp does not compile with MinGW-w64 13's sys/stat.h,
        # Ubuntu 26.04's: 24.04's is older. LIBTYPE names MXE's gcc-ar
        cmake_core "$CORES_DIR/azahar" citra_libretro -DLIBTYPE=STATIC \
            -DENABLE_LIBRETRO=ON -DENABLE_LTO=OFF
        keep "$CORES_DIR/azahar/build-windows/bin/Release/azahar_libretro.dll"
        ;;
    parallel-n64)
        make_core "$CORES_DIR/parallel-n64" WITH_DYNAREC=x86_64 \
            HAVE_THR_AL=1 HAVE_PARALLEL=1 HAVE_PARALLEL_RSP=1 ORE=1
        keep "$CORES_DIR/parallel-n64/parallel_n64_libretro.dll"
        ;;
    beetle-vb)
        make_core "$CORES_DIR/beetle-vb-libretro" ORE=1
        keep "$CORES_DIR/beetle-vb-libretro/mednafen_vb_libretro.dll"
        ;;
    pokemini)
        make_core "$CORES_DIR/PokeMini" ORE=1
        keep "$CORES_DIR/PokeMini/pokemini_libretro.dll"
        ;;
    genesis-plus-gx)
        make_core "$CORES_DIR/Genesis-Plus-GX" -f Makefile.libretro ORE=1
        keep "$CORES_DIR/Genesis-Plus-GX/genesis_plus_gx_libretro.dll"
        ;;
    picodrive)
        make_core "$CORES_DIR/picodrive" -f Makefile.libretro ORE=1
        keep "$CORES_DIR/picodrive/picodrive_libretro.dll"
        ;;
    beetle-saturn)
        make_core "$CORES_DIR/beetle-saturn-libretro" HAVE_ORE=1
        keep "$CORES_DIR/beetle-saturn-libretro/mednafen_saturn_libretro.dll"
        ;;
    flycast)
        cmake_core "$CORES_DIR/flycast" all -DLIBRETRO=ON
        keep "$CORES_DIR/flycast/build-windows/flycast_libretro.dll"
        ;;
    *)
        echo "unknown core: $core" >&2
        exit 1
        ;;
    esac
done
