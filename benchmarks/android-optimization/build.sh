#!/bin/bash
set -eu
cd "$(dirname "$0")"
V=${V:-$(cat "/Volumes/apple external/AndroidVM/run/ams-root")}
export V ZVEC_ROOT="$V/cache"
out="${O:-$V/benchmarks/ams-opt-v1}/$1"
python3 prepare.py "$out" "$2" "$3"
bash "$out/src/android/build.sh"
