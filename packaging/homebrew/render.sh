#!/usr/bin/env bash
# Fills the Homebrew formula template from a published release's checksums.
#
# Usage: packaging/homebrew/render.sh <version> <sha-macos-arm64> <sha-macos-x86_64> <sha-linux-x86_64>
# The result is written to stdout; copy it to Formula/myterm-installer.rb in the tap.
set -euo pipefail
[ "$#" -eq 4 ] || { echo "usage: $0 <version> <sha-macos-arm64> <sha-macos-x86_64> <sha-linux-x86_64>" >&2; exit 2; }

version=${1#v}
for sha in "$2" "$3" "$4"; do
  [[ "$sha" =~ ^[0-9a-f]{64}$ ]] || { echo "error: not a sha256: $sha" >&2; exit 1; }
done

out=$(sed \
  -e "s/@VERSION@/$version/g" \
  -e "s/@SHA_MACOS_ARM64@/$2/" \
  -e "s/@SHA_MACOS_X86_64@/$3/" \
  -e "s/@SHA_LINUX_X86_64@/$4/" \
  "$(dirname "$0")/myterm-installer.rb.template")

if grep -q '@[A-Z_0-9]*@' <<< "$out"; then
  echo "error: a placeholder was left unfilled" >&2
  exit 1
fi
printf '%s\n' "$out"
