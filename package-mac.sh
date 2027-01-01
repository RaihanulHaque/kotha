#!/bin/bash
# Builds dist/Kotha.app and dist/Kotha_VERSION_macos.zip, for Apple and Intel Macs in one. Needs Xcode's command line tools.
# Without KOTHA_SIGN="name of a certificate" it is signed for nobody in particular: then the Mac asks for the permissions
# again after every new build, and says no to a zip that came through a browser. install.sh is not affected by the latter.
set -euo pipefail
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# Without this the program would carry the builder's home folder in its error messages.
export RUSTFLAGS="--remap-path-prefix=$PWD=/kotha --remap-path-prefix=$HOME=/build"
export MACOSX_DEPLOYMENT_TARGET=12.0
rustup target add aarch64-apple-darwin x86_64-apple-darwin 2>/dev/null
cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
app=$work/Kotha.app/Contents
mkdir -p "$app/MacOS" "$app/Resources/models" "$work/kotha.iconset"
lipo -create -output "$app/MacOS/kotha" target/{aarch64,x86_64}-apple-darwin/release/kotha
cp models/bn.tzf models/silero_vad.onnx "$app/Resources/models"
cp NOTICE LICENSE "$app/Resources"
for size in 16 32 128 256; do
  sips -z $size $size assets/kotha.png --out "$work/kotha.iconset/icon_${size}x$size.png" >/dev/null
done
for size in 16 128; do
  sips -z $((size * 2)) $((size * 2)) assets/kotha.png --out "$work/kotha.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns -o "$app/Resources/kotha.icns" "$work/kotha.iconset"
cat > "$app/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key><string>app.kotha.Kotha</string>
	<key>CFBundleName</key><string>Kotha</string>
	<key>CFBundleExecutable</key><string>kotha</string>
	<key>CFBundleIconFile</key><string>kotha</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
	<key>LSUIElement</key><true/>
	<key>LSAppNapIsDisabled</key><true/>
	<key>NSHighResolutionCapable</key><true/>
	<key>NSMicrophoneUsageDescription</key><string>Kotha turns your voice into text. The sound stays on this Mac and is not saved.</string>
</dict>
</plist>
P
plutil -lint -s "$app/Info.plist"
codesign --force --sign "${KOTHA_SIGN:--}" "$work/Kotha.app"
codesign --verify --strict "$work/Kotha.app"
mkdir -p dist
rm -rf dist/Kotha.app
ditto "$work/Kotha.app" dist/Kotha.app
ditto -c -k --keepParent dist/Kotha.app "dist/Kotha_${version}_macos.zip"
# For install.sh: upload it to the release together with the zip.
(cd dist && shasum -a 256 "Kotha_${version}_macos.zip" > SHA256SUMS-macos)
echo "dist/Kotha_${version}_macos.zip"
