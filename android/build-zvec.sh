#!/bin/bash
# Run from the repository root with a space-free external toolchain path.
set -euo pipefail
: "${V:?set V to the external Android toolchain directory}"
export TMPDIR="$V/tmp/" PATH="$V/cache/venv/bin:$PATH"
src="$V/cache/zvec-upstream"
build="$V/cache/zbuild"
rev=0dadec64a5d8d0bb8e7293e9c36ce5e82feb3acc
if [[ ! -d "$src/.git" ]]; then
    git clone --no-checkout --depth 1 https://github.com/alibaba/zvec.git "$src"
    git -C "$src" fetch --depth 1 origin "$rev"
    git -C "$src" checkout --detach "$rev"
fi
[[ $(git -C "$src" rev-parse HEAD) = "$rev" ]] || { echo "Expected Zvec $rev in $src"; exit 1; }
git -C "$src" submodule update --init --depth 1 --jobs 4
ndk="$V/sdk/android-ndk-r27c"
cmake -S "$src" -B "$build" -G Ninja \
    -DANDROID_NDK="$ndk" -DCMAKE_TOOLCHAIN_FILE="$ndk/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-30 -DANDROID_STL=c++_static \
    -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON -DCMAKE_BUILD_TYPE=Release \
    -DBUILD_C_BINDINGS=ON -DBUILD_ZVEC_SHARED=OFF -DBUILD_ZVEC_CORE_SHARED=OFF \
    -DBUILD_ZVEC_AILEGO_SHARED=OFF -DENABLE_NATIVE=OFF -DAUTO_DETECT_ARCH=OFF \
    -DCMAKE_INSTALL_PREFIX="$build/install"
ninja -C "$build" -j"${JOBS:-7}" zvec_c_api
