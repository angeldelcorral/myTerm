#!/usr/bin/env bash
# Builds myTerm and then the installer that embeds it, in that order.
#
# Do not build both in one `cargo build -p myterm -p myterm-installer`: Cargo may
# compile them in parallel, and the installer would embed a stale myterm binary.
#
# Usage: packaging/build.sh [--target <triple>]
set -euo pipefail
cd "$(dirname "$0")/.."

target_args=()
dir=target/release
if [ "${1:-}" = "--target" ]; then
  target_args=(--target "$2")
  dir="target/$2/release"
fi

cargo build --release -p myterm ${target_args[@]+"${target_args[@]}"}
exe=""
case "${2:-$(uname -s)}" in *windows* | MINGW* | MSYS*) exe=".exe" ;; esac
MYTERM_BIN="$PWD/$dir/myterm$exe" cargo build --release -p myterm-installer ${target_args[@]+"${target_args[@]}"}
echo "installer: $dir/myterm-installer$exe"
