#!/bin/bash
# Adds the native programs, their libraries and the web UI to the APK, by way of an empty folder: package.sh APK FOLDER
# An app may only execute files that Android unpacked from its APK, and only lib*.so are unpacked, hence the names.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
apk=$1 stage=$2
native=$stage/lib/arm64-v8a
mkdir -p "$native" "$stage/assets"

echo "de945afaf48660a0d7370d7f631dc964a4cceb46b9cfe0c92ede9061df4cc5e6  $SURREALDB_TGZ" | shasum -a 256 -c - > /dev/null
tar -xOf "$SURREALDB_TGZ" surreal > "$native/libsurreal_bin.so"

tested=3bf24656f9ad477414927c45e91741782a149d2df5a9bc719cb00cf1b80ab44c
[[ $(shasum -a 256 < "$GLIBC_RUNTIME") == "$tested "* ]] ||
    echo "warning: GLIBC_RUNTIME is not the archive this app was tested with" >&2
for library in ld-linux-aarch64.so.1 libc.so.6 libm.so.6 libdl.so.2 libpthread.so.0 librt.so.1 libresolv.so.2 \
    libgcc_s.so.1 libstdc++.so.6 libnss_android.so.2; do
    tar -xOf "$GLIBC_RUNTIME" "${GLIBC_RUNTIME_LIB:-./system/opt/glibcrt/lib}/$library" > "$native/libkylin_${library#lib}.so"
done

"$here/native/build.sh" "$native"
cp "$here/out/daemon/agent-memoryd" "$native/libagent_memoryd.so"
cp -R "$here/out/daemon/ui" "$stage/assets/ui"
(cd "$stage" && zip -q -r "$apk" lib assets)
