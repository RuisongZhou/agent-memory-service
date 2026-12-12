#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
: "${V:?set V to the Android toolchain directory (without spaces)}"
source env.sh
export ANDROID_USER_HOME="$V/home/.android"
export JAVA_TOOL_OPTIONS="-Djava.io.tmpdir=$TMPDIR -Duser.home=$V/home"
platform="$V/sdk/android-36"
out="$V/cache/ams"
work=$(mktemp -d "$TMPDIR/build.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/gen" "$out"
cargo build --locked --release --target aarch64-linux-android -p memory-android
for f in java/dev/moss/memory/*.aidl; do aidl --lang=java -Ijava -p"$platform/framework.aidl" -o"$work/gen" "$f"; done
key="$out/debug.jks"
if [[ ! -f "$key" ]]; then
    keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias androiddebugkey -keyalg RSA -validity 3650 -dname CN=LocalDebug
fi
apps=(service test)
if [[ ${MANAGER:-0} == 1 ]]; then apps+=(manager); fi
for name in "${apps[@]}"; do
    dir="$work/$name"
    mkdir -p "$dir/classes"
    assets=()
    if [[ $name = manager ]]; then
        manifest=manager/AndroidManifest.xml
        src=manager/MemoryActivity.java
        (cd ../web && npm run build -- --mode manager --outDir "$dir/ui")
        assets=(-A "$dir/ui")
    elif [[ $name = service ]]; then
        manifest=AndroidManifest.xml
        src=java/dev/moss/memory/AgentMemoryService.java
        mkdir -p "$dir/lib/arm64-v8a"
        if [[ -n "${ZVEC_ROOT:-}" ]]; then
            "$bin/llvm-strip" --strip-unneeded "$ZVEC_ROOT/zbuild/lib/libzvec_c_api.so" -o "$dir/lib/arm64-v8a/libzvec_c_api.so"
        fi
        cp "$CARGO_TARGET_DIR/aarch64-linux-android/release/libmemory_service.so" "$dir/lib/arm64-v8a/"
    else
        manifest=test/AndroidManifest.xml
        src=test/BinderTest.java
        if [[ -n "${ZVEC_ROOT:-}" ]]; then
            libs="$dir/lib/arm64-v8a"
            mkdir -p "$libs"
            cp "$work/service/lib/arm64-v8a/libzvec_c_api.so" "$libs/"
            "$bin/aarch64-linux-android30-clang" -O2 -shared -fPIC -Wl,-z,max-page-size=16384 \
                -I"$ZVEC_ROOT/zvec-upstream/src/include" test/vectors.c -L"$libs" -lzvec_c_api \
                -o "$libs/libvector_test.so"
        fi
    fi
    javac -source 8 -target 8 -bootclasspath "$platform/android.jar:$V/sdk/android-16/core-lambda-stubs.jar" -d "$dir/classes" "$src" "$work"/gen/dev/moss/memory/*.java
    jar cf "$dir/classes.jar" -C "$dir/classes" .
    d8 --min-api 30 --lib "$platform/android.jar" --output "$dir" "$dir/classes.jar"
    aapt2 link -I "$platform/android.jar" --manifest "$manifest" --min-sdk-version 30 --target-sdk-version 36 ${assets[@]+"${assets[@]}"} -o "$dir/raw.apk"
    (cd "$dir"; zip -q raw.apk classes.dex; if [[ -d lib ]]; then zip -q raw.apk lib/arm64-v8a/*.so; fi)
    zipalign -f 4 "$dir/raw.apk" "$dir/aligned.apk"
    apksigner sign --ks "$key" --ks-pass pass:android --out "$out/$name.apk" "$dir/aligned.apk"
    apksigner verify "$out/$name.apk"
done
