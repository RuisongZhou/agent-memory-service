#!/bin/bash
# Builds the native libraries, then packages the APKs into $V/cache/ams.
set -euo pipefail
cd "$(dirname "$0")"
: "${V:?set V to the Android toolchain directory (without spaces)}"
: "${ANDROID_HOME:?set ANDROID_HOME to an SDK with platform 36 and build-tools 36.0.0}"
source env.sh
export ANDROID_USER_HOME="$V/home/.android" GRADLE_USER_HOME="${GRADLE_USER_HOME:-$V/cache/gradle}"
out="$V/cache/ams"
work=$(mktemp -d "$TMPDIR/build.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
cargo build --locked --release --target aarch64-linux-android -p memory-android
# KEYSTORE selects another key, such as the debug key that signs a local AgentRuntimeService.
key="${KEYSTORE:-$out/debug.jks}"
if [[ ! -f "$key" ]]; then
    keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias androiddebugkey -keyalg RSA -validity 3650 -dname CN=LocalDebug
fi
libs="$work/service/arm64-v8a"
testlibs="$work/test/arm64-v8a"
mkdir -p "$libs" "$testlibs"
cp "$CARGO_TARGET_DIR/aarch64-linux-android/release/libmemory_service.so" "$libs/"
if [[ -n "${ZVEC_ROOT:-}" ]]; then
    "$bin/llvm-strip" --strip-unneeded "$ZVEC_ROOT/zbuild/lib/libzvec_c_api.so" -o "$libs/libzvec_c_api.so"
    cp "$libs/libzvec_c_api.so" "$testlibs/"
    "$bin/aarch64-linux-android30-clang" -O2 -shared -fPIC -Wl,-z,max-page-size=16384 \
        -I"$ZVEC_ROOT/zvec-upstream/src/include" test/vectors.c -L"$testlibs" -lzvec_c_api \
        -o "$testlibs/libvector_test.so"
fi
apps=(service test)
if [[ ${MANAGER:-0} == 1 ]]; then
    apps+=(manager)
    (cd ../web && npm run build -- --outDir "$work/ui")
fi
tasks=()
for name in "${apps[@]}"; do tasks+=(":$name:assembleRelease"); done
./gradlew --project-cache-dir "$V/cache/ams-gradle/cache" -PbuildRoot="$V/cache/ams-gradle" -Pkeystore="$key" \
    -PruntimeDir="${RUNTIME_DIR:-../../agent-runtime-service}" \
    -PserviceLibs="$work/service" -PtestLibs="$work/test" -PmanagerAssets="$work/ui" "${tasks[@]}"
for name in "${apps[@]}"; do
    cp "$V/cache/ams-gradle/$name/outputs/apk/release/$name-release.apk" "$out/$name.apk"
    rm -f "$out/$name.apk.idsig" # Left by earlier builds, breaks incremental installs.
done
