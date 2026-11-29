#!/bin/bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
profile="${1:-release}"
case "$profile" in
  debug) cargo_profile=dev;;
  release) cargo_profile=release;;
  *) printf 'Usage: %s [debug|release]\n' "$0" >&2; exit 2;;
esac
cd "$root"
cargo build --locked --profile "$cargo_profile"
app="$root/dist/Desktop Assistant P0.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/target/$profile/desktop-assistant" "$app/Contents/MacOS/desktop-assistant"
cp "$root/assets/Info.plist" "$app/Contents/Info.plist"
/usr/bin/plutil -lint "$app/Contents/Info.plist"
/usr/bin/codesign --force --sign - "$app"
/usr/bin/codesign --verify --strict "$app"
printf 'Built: %s\n' "$app"
