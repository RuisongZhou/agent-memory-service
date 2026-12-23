#!/bin/bash
# Builds the launcher into FOLDER with clang and the linker that comes with Rust: native/build.sh FOLDER
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$1
sysroot=$(rustc --print sysroot)
lld=$sysroot/lib/rustlib/$(rustc -vV | awk '/^host:/ { print $2 }')/bin/gcc-ld/ld.lld
clang --target=aarch64-linux-android29 -c "$here/launch.S" -o "$out/launch.o"
DYLD_LIBRARY_PATH="$sysroot/lib" "$lld" -m aarch64linux -pie --no-dynamic-linker -z noexecstack -z max-page-size=16384 \
    -o "$out/libagent_launcher.so" "$out/launch.o"
rm "$out/launch.o"
