#!/usr/bin/env bash
# Smoke test for a built installer: install into a temporary prefix, check the
# result, reinstall, uninstall. Never touches a real installation of myTerm.
#
# Usage: packaging/ci/smoke.sh <installer> <myterm-binary-that-was-embedded>
set -euo pipefail

installer=$1
binary=$2
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
prefix="$work/prefix"

case "${RUNNER_OS:-$(uname -s)}" in
  Linux) os=Linux ;;
  macOS | Darwin) os=macOS ;;
  Windows | MINGW* | MSYS*) os=Windows ;;
  *) echo "unknown OS: ${RUNNER_OS:-$(uname -s)}" >&2; exit 1 ;;
esac

fail() { echo "SMOKE FAILED: $*" >&2; exit 1; }

"$installer" --version
"$installer" --help | grep -q -- '--uninstall' || fail "help does not mention --uninstall"

"$installer" --dry-run --yes --prefix "$prefix" > /dev/null
[ ! -e "$prefix" ] || fail "a dry run wrote files"

"$installer" --yes --prefix "$prefix"

lnk=""
case "$os" in
  Linux)
    installed="$prefix/bin/myterm"
    [ -f "$prefix/share/applications/myterm.desktop" ] || fail "desktop entry missing"
    [ -f "$prefix/share/icons/hicolor/256x256/apps/myterm.png" ] || fail "icon missing"
    [ -f "$prefix/share/icons/hicolor/scalable/apps/myterm.svg" ] || fail "svg icon missing"
    ;;
  macOS)
    installed="$prefix/myTerm.app/Contents/MacOS/myterm"
    plutil -lint "$prefix/myTerm.app/Contents/Info.plist" || fail "Info.plist is not valid"
    plutil -extract NSLocalNetworkUsageDescription raw "$prefix/myTerm.app/Contents/Info.plist" > /dev/null ||
      fail "the local network usage description is missing"
    codesign --verify --strict "$prefix/myTerm.app" || fail "the app signature is not valid"
    [ -f "$prefix/myTerm.app/Contents/Resources/myterm.icns" ] || fail "icns missing"
    ;;
  Windows)
    installed="$prefix/myTerm/myterm.exe"
    [ -f "$prefix/myTerm/myterm.ico" ] || fail "ico missing"
    lnk="$(cygpath -u "$APPDATA")/Microsoft/Windows/Start Menu/Programs/myTerm.lnk"
    [ -s "$lnk" ] || fail "Start Menu shortcut missing: $lnk"
    ;;
esac
[ -x "$installed" ] || fail "installed binary is not executable: $installed"
# On macOS signing rewrites the binary, so the signature check above stands in.
[ "$os" = macOS ] || cmp "$binary" "$installed" || fail "installed binary differs from the embedded one"

again=$("$installer" --yes --prefix "$prefix")
grep -q unchanged <<< "$again" || fail "a second install should report unchanged files"
! grep -q 'backup' <<< "$again" || fail "a second install must not create backups"

# The update hand-over: with its input already closed the installer must not
# hang, and over an identical install it changes nothing.
waited=$("$installer" --yes --prefix "$prefix" --after-exit < /dev/null)
grep -q unchanged <<< "$waited" || fail "--after-exit should install normally once input is closed"

"$installer" --uninstall --yes --prefix "$prefix"
[ ! -e "$installed" ] || fail "uninstall left the binary behind"
if [ -n "$lnk" ]; then
  [ ! -e "$lnk" ] || fail "uninstall left the Start Menu shortcut behind"
fi

echo "smoke ok ($os)"
