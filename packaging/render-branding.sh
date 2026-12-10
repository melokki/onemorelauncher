#!/bin/sh
# SVG artwork authoring only; not used by Cargo, local installs or Marketplace.
set -eu
[ "$(uname -s)" = Darwin ] || { echo 'Run on macOS with Inkscape and iconutil to regenerate all branding assets.' >&2; exit 1; }
command -v inkscape >/dev/null
command -v iconutil >/dev/null
assets=$(cd "$(dirname "$0")/../assets/branding" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
mkdir "$work/app.iconset"
for size in 16 32 128 256 512; do
    inkscape "$assets/app-icon.svg" --export-filename="$work/app.iconset/icon_${size}x${size}.png" --export-width="$size" --export-height="$size"
    double=$((size * 2))
    inkscape "$assets/app-icon.svg" --export-filename="$work/app.iconset/icon_${size}x${size}@2x.png" --export-width="$double" --export-height="$double"
done
iconutil -c icns "$work/app.iconset" -o "$work/app-icon.icns"
inkscape "$assets/tray-icon.svg" --export-filename="$work/tray-icon.png" --export-width=32 --export-height=32
install -m 644 "$work/app.iconset/icon_512x512@2x.png" "$assets/generated/app-icon.png"
install -m 644 "$work/app-icon.icns" "$assets/generated/app-icon.icns"
install -m 644 "$work/tray-icon.png" "$assets/generated/tray-icon.png"
