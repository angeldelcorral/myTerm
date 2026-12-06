#!/bin/sh
# Downloads the myTerm installer for this machine, checks its checksum, runs it.
#
#   curl -fsSL https://raw.githubusercontent.com/angeldelcorral/myTerm/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/angeldelcorral/myTerm/main/install.sh | sh -s -- --yes
#
# Arguments after `--` go to the installer (see `myterm-installer --help`).
# Windows has no shell script: download myterm-installer-windows-x86_64.exe from
# https://github.com/angeldelcorral/myTerm/releases/latest and run it.
#
# For tests and mirrors: MYTERM_BASE_URL replaces the download location, and
# MYTERM_OS / MYTERM_ARCH replace `uname -s` / `uname -m`.
set -eu

repo="angeldelcorral/myTerm"
base="${MYTERM_BASE_URL:-https://github.com/$repo/releases/latest/download}"
os="${MYTERM_OS:-$(uname -s)}"
arch="${MYTERM_ARCH:-$(uname -m)}"

die() {
  echo "error: $*" >&2
  exit 1
}

case "$os/$arch" in
  Linux/x86_64 | Linux/amd64) asset="myterm-installer-linux-x86_64" ;;
  Darwin/arm64 | Darwin/aarch64) asset="myterm-installer-macos-arm64" ;;
  Darwin/x86_64) asset="myterm-installer-macos-x86_64" ;;
  MINGW* | MSYS* | CYGWIN*)
    die "on Windows download myterm-installer-windows-x86_64.exe from https://github.com/$repo/releases/latest"
    ;;
  *) die "no installer is published for $os on $arch" ;;
esac

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "Downloading $asset ..."
curl -fsSL "$base/$asset" -o "$tmp/$asset" || die "could not download $base/$asset"
curl -fsSL "$base/$asset.sha256" -o "$tmp/$asset.sha256" || die "could not download the checksum"

expected=$(cut -d ' ' -f 1 "$tmp/$asset.sha256")
if command -v sha256sum > /dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$asset" | cut -d ' ' -f 1)
elif command -v shasum > /dev/null 2>&1; then
  actual=$(shasum -a 256 "$tmp/$asset" | cut -d ' ' -f 1)
else
  die "neither sha256sum nor shasum is available to verify the download"
fi
[ -n "$expected" ] && [ "$expected" = "$actual" ] || die "checksum mismatch; the download was discarded"

chmod +x "$tmp/$asset"

# When piped from curl, stdin is the script itself, so give the installer the
# terminal: otherwise it cannot show its screens or ask for confirmation.
# The installer is not exec'd so the temporary directory is still removed.
status=0
# The probe runs in a subshell: a failed redirection on a special builtin
# would otherwise make a POSIX shell exit.
if ( : < /dev/tty ) 2> /dev/null; then
  "$tmp/$asset" "$@" < /dev/tty || status=$?
else
  "$tmp/$asset" "$@" || status=$?
fi
exit "$status"
