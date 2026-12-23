#!/bin/bash
# Builds agent-memoryd (arm64 Linux, glibc) and its web UI from a pinned commit of legacy/linux into out/daemon/.
# Needs Docker on an arm64 host and Node.js 22.12+ with npm. CONTAINER_PROXY is a proxy URL as seen from a container.
set -euo pipefail
commit=09c45c5389e568ffb30bc241d9d80641ac3fa6eb
# Its glibc (2.41) must not be newer than the one packaged with the app.
image=rust:1.100.1-trixie@sha256:a089a104fd16213868771886c1975112d67643045402da01cdce676090f1bd44
# mimalloc compiles in the time of the build. With this one the result is the binary that was tested on the device.
built=1796262260
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
out=$here/../out/daemon
git -C "$repo" cat-file -e "$commit^{commit}" 2> /dev/null || git -C "$repo" fetch origin legacy/linux
rm -rf "$out"
mkdir -p "$out"
out=$(cd "$out" && pwd)
# Not below out/: in a folder that Git ignores, Tailwind also scans node_modules, which changes the stylesheet.
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
git -C "$repo" archive "$commit" | tar -x -C "$src"

# The profile is the tested one as well: in "release" a panic ends the daemon, in "fast" only the task it is in.
docker run --rm -v "$src:/src:ro" -v "$out:/out" -w /src -e CARGO_TARGET_DIR=/target -e SOURCE_DATE_EPOCH=$built \
    ${CONTAINER_PROXY:+-e http_proxy="$CONTAINER_PROXY" -e https_proxy="$CONTAINER_PROXY"} "$image" \
    sh -c "cargo build --locked --profile fast -p memory-service --bin agent-memoryd &&
        install -o $(id -u) -g $(id -g) /target/fast/agent-memoryd /out/"

(cd "$src/web" && npm ci --no-audit --no-fund && npm run build)
mv "$src/web/dist" "$out/ui"
# The system WebView may be Chromium 101. This web UI uses oklch() colors (Chrome 111) and range media queries
# (Chrome 104), without which colors and the desktop layout are lost.
for css in "$out"/ui/assets/*.css; do
    npx --yes lightningcss-cli@1.33.0 --targets 'chrome 101' --minify "$css" -o "$css.lowered"
    mv "$css.lowered" "$css"
done
