#!/bin/sh
# Builds target/release/CodesHQ.app. With --install, also puts it in
# ~/Applications (replacing an older copy), so Spotlight and Launchpad find it.
#
# The folder has no space on purpose: Claude Code runs the hook's path through
# a shell, unquoted. Menus, the Dock and Spotlight still say "Codes HQ".
set -eu
cd "$(dirname "$0")/../.."
command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"

cargo build --release -p codes-hq -p codes-hq-hook

app=target/release/CodesHQ.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/codes-hq target/release/codes-hq-hook "$app/Contents/MacOS/"
cp -R assets "$app/Contents/Resources/assets"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/app/Cargo.toml | head -1)
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
swift packaging/macos/icon.swift packaging/codes-hq.svg "$tmp/icon.png"
mkdir "$tmp/AppIcon.iconset"
for s in 16 32 128 256 512; do
    sips -z "$s" "$s" "$tmp/icon.png" --out "$tmp/AppIcon.iconset/icon_${s}x${s}.png" >/dev/null
    sips -z $((s * 2)) $((s * 2)) "$tmp/icon.png" --out "$tmp/AppIcon.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$tmp/AppIcon.iconset" -o "$app/Contents/Resources/AppIcon.icns"

# Ad-hoc signed: enough to run on this Mac (not to hand to others).
codesign --force --sign - "$app/Contents/MacOS/codes-hq-hook"
codesign --force --sign - "$app"
echo "Built $app"

if [ "${1:-}" = --install ]; then
    mkdir -p "$HOME/Applications"
    rm -rf "$HOME/Applications/CodesHQ.app"
    ditto "$app" "$HOME/Applications/CodesHQ.app"
    echo "Installed ~/Applications/CodesHQ.app. Open Codes HQ from Spotlight or Launchpad."
fi
