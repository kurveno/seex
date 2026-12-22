#!/usr/bin/env bash
# Packages the release binary as a macOS app bundle and a DMG installer. Run
# after `cargo build --release --bin seex` (or pass the target triple used for
# the build).
set -euo pipefail

cd "$(dirname "$0")/.."

version_from_cargo() {
    sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1
}

tag="${1:-v$(version_from_cargo)}"
host="$(rustc -vV | sed -n 's/^host: //p')"
target="${2:-$host}"
arch="${target%%-*}"
version="${tag#v}"
name="seex-$tag-macos-$arch"

if [[ "$target" == "$host" && ! -d "target/$target/release" ]]; then
    release_dir="target/release"
else
    release_dir="target/$target/release"
fi

binary="$release_dir/seex"
icns="$(find "$release_dir/build" -name seex.icns -print -quit 2>/dev/null || true)"

if [[ ! -x "$binary" ]]; then
    echo "missing release binary: $binary" >&2
    exit 1
fi
if [[ -z "$icns" ]]; then
    echo "missing macOS app icon under $release_dir/build (was build.rs run?)" >&2
    exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

app="$work/seex.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/seex"
chmod 755 "$app/Contents/MacOS/seex"
cp "$icns" "$app/Contents/Resources/seex.icns"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>seex</string>
    <key>CFBundleExecutable</key>
    <string>seex</string>
    <key>CFBundleIconFile</key>
    <string>seex.icns</string>
    <key>CFBundleIdentifier</key>
    <string>com.kurveno.seex</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>seex</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
EOF

# An ad-hoc signature keeps the bundle valid on Apple silicon without requiring
# a Developer ID certificate. Release downloads still need Gatekeeper's
# one-time "Open" confirmation unless the app is notarized.
codesign --force --sign - "$app/Contents/MacOS/seex"
codesign --force --sign - "$app"

mkdir -p dist

# Drag-to-Applications DMG.
mkdir -p "$work/dmg"
cp -R "$app" "$work/dmg/seex.app"
ln -s /Applications "$work/dmg/Applications"
hdiutil create \
    -volname "seex $version" \
    -srcfolder "$work/dmg" \
    -ov \
    -format UDZO \
    "dist/$name.dmg" >/dev/null

echo "dist/$name.dmg"
