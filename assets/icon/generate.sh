#!/usr/bin/env bash
# Regenerates every raster icon from myterm.svg.
# Needs: rsvg-convert (librsvg), ImageMagick (`magick`), python3.
set -euo pipefail
cd "$(dirname "$0")"

SVG=myterm.svg
mkdir -p png
for size in 16 24 32 48 64 128 256 512 1024; do
  rsvg-convert -w "$size" -h "$size" "$SVG" -o "png/${size}.png"
done

# Windows icon: PNG-compressed entries for every size Explorer asks for.
magick png/16.png png/24.png png/32.png png/48.png png/64.png png/128.png png/256.png myterm.ico

# Window icon embedded in the binary: raw 64x64 RGBA, no image decoder needed.
magick png/64.png -depth 8 rgba:window-icon-64.rgba

# macOS icon: an ICNS container holding PNG payloads.
python3 - <<'PY'
import struct
chunks = [(b"icp4", 16), (b"icp5", 32), (b"icp6", 64), (b"ic07", 128),
          (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)]
body = b""
for kind, size in chunks:
    data = open(f"png/{size}.png", "rb").read()
    body += kind + struct.pack(">I", len(data) + 8) + data
open("myterm.icns", "wb").write(b"icns" + struct.pack(">I", len(body) + 8) + body)
PY
echo "icons regenerated"
