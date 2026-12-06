#!/usr/bin/env bash
# Installs myTerm with its icon and desktop entry.
#
#   packaging/linux/install.sh              install under ~/.local (no root needed)
#   PREFIX=/usr/local packaging/linux/install.sh   system-wide (run with sudo)
#   packaging/linux/install.sh --uninstall  remove what this script installed
#
# Build first: cargo build --release -p myterm
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
prefix="${PREFIX:-$HOME/.local}"
bin="$prefix/bin/myterm"
desktop="$prefix/share/applications/myterm.desktop"
icons="$prefix/share/icons/hicolor"
sizes="16 24 32 48 64 128 256 512"

refresh_caches() {
  command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f "$icons" || true
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$prefix/share/applications" || true
}

if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$bin" "$desktop" "$icons/scalable/apps/myterm.svg"
  for size in $sizes; do rm -f "$icons/${size}x${size}/apps/myterm.png"; done
  refresh_caches
  echo "myTerm removed from $prefix"
  exit 0
fi

src="$root/target/release/myterm"
if [ ! -x "$src" ]; then
  echo "error: $src not found. Run: cargo build --release -p myterm" >&2
  exit 1
fi

install -Dm755 "$src" "$bin"
install -Dm644 "$root/packaging/linux/myterm.desktop" "$desktop"
install -Dm644 "$root/assets/icon/myterm.svg" "$icons/scalable/apps/myterm.svg"
for size in $sizes; do
  install -Dm644 "$root/assets/icon/png/${size}.png" "$icons/${size}x${size}/apps/myterm.png"
done
refresh_caches

echo "myTerm installed in $prefix"
case ":$PATH:" in
  *":$prefix/bin:"*) ;;
  *) echo "note: $prefix/bin is not in your PATH; the launcher entry still works." ;;
esac
