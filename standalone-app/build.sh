#!/bin/bash
# Builds the standalone "Agent 记忆" app with aapt2, javac, d8 and apksigner. README.md lists the inputs.
#   standalone-app/build.sh                    out/agent-memory.apk
#   VARIANT=com.kylin100.agentmemory.test standalone-app/build.sh
#       the same code as a debuggable package of that name, for fault tests. It uses port 18765 and its own label, so
#       that it runs beside the real app. Output: out/variant/agent-memory.apk
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
: "${ANDROID_HOME:?set ANDROID_HOME to an SDK with platform 36 and build-tools 36.0.0}"
: "${GLIBC_RUNTIME:?set GLIBC_RUNTIME to the glibc runtime archive}"
: "${SURREALDB_TGZ:?set SURREALDB_TGZ to surreal-v3.3.5.linux-arm64.tgz}"
: "${KEYSTORE:?set KEYSTORE to the signing key store. Updates need the key of the installed app}"
: "${KEYSTORE_PASSWORD:?set KEYSTORE_PASSWORD}" "${KEY_ALIAS:?set KEY_ALIAS}"
export GLIBC_RUNTIME SURREALDB_TGZ KEYSTORE_PASSWORD
[ -x "$here/out/daemon/agent-memoryd" ] || { echo "Run standalone-app/daemon/build.sh first." >&2; exit 1; }
tools=$ANDROID_HOME/build-tools/36.0.0
platform=$ANDROID_HOME/platforms/android-36/android.jar
variant=${VARIANT:-}
out=$here/out${variant:+/variant}
work=$out/build
rm -rf "$work"
mkdir -p "$work/res" "$work/gen" "$work/classes" "$work/dex" "$work/check" "$work/package"

cp -R "$here/res" "$work/res/src"
[ -z "$variant" ] || perl -pi -e 's/Agent 记忆/Agent 记忆（测试）/' "$work/res/src/values/strings.xml"
echo "package com.kylin100.agentmemory; final class Config { static final int PORT = ${variant:+1}8765; }" > "$work/gen/Config.java"
"$tools/aapt2" compile --dir "$work/res/src" -o "$work/res/res.zip"
"$tools/aapt2" link -o "$work/app.apk" -I "$platform" --manifest "$here/AndroidManifest.xml" \
    ${variant:+--rename-manifest-package "$variant" --debug-mode} \
    --java "$work/gen" --auto-add-overlay "$work/res/res.zip"
find "$here/src" "$work/gen" -name '*.java' | sed 's/.*/"&"/' > "$work/sources.txt"
javac --release 11 -nowarn -classpath "$platform" -d "$work/classes" @"$work/sources.txt"

# The backup format is checked before anything is packaged. Android brings its own org.json, the host does not.
json=$here/out/deps/json-20250517.jar
[ -f "$json" ] || curl -fsSL --create-dirs -o "$json" https://repo1.maven.org/maven2/org/json/json/20250517/json-20250517.jar
echo "3ea61b2a06e31edf1c91134fe9106b0ebb16628be169f3db75bc7a2b06b45796  $json" | shasum -a 256 -c - > /dev/null
javac -nowarn -classpath "$work/classes:$platform" -d "$work/check" "$here/checks/Checks.java"
java -classpath "$work/check:$work/classes:$json:$platform" com.kylin100.agentmemory.Checks

(cd "$work/classes" && find . -name '*.class' > "$work/classes.txt" &&
    "$tools/d8" --release --min-api 34 --lib "$platform" --output "$work/dex" @"$work/classes.txt")
(cd "$work/dex" && zip -q "$work/app.apk" classes*.dex)
"$here/package.sh" "$work/app.apk" "$work/package"
"$tools/zipalign" -f -P 16 4 "$work/app.apk" "$work/aligned.apk"
"$tools/apksigner" sign --ks "$KEYSTORE" --ks-pass env:KEYSTORE_PASSWORD --ks-key-alias "$KEY_ALIAS" \
    --v4-signing-enabled false --out "$out/agent-memory.apk" "$work/aligned.apk"
"$tools/apksigner" verify "$out/agent-memory.apk"
echo "$out/agent-memory.apk"
