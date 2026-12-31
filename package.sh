#!/bin/bash
# Builds dist/NAME_VERSION_amd64.deb. Zig links it against the system library of Ubuntu 22.04 and Mint 21, so that it also runs there.
set -euo pipefail
cd "$(dirname "$0")"
name=$(sed -n 's/^name = "\(.*\)"/\1/p' Cargo.toml | head -1)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ ! -x target/zig/bin/cargo-zigbuild ]; then
  python3 -m venv target/zig 2>/dev/null || uv venv -q target/zig
  target/zig/bin/pip install -q ziglang cargo-zigbuild 2>/dev/null || uv pip install -q --python target/zig/bin/python ziglang cargo-zigbuild
fi
mkdir -p dist
# Without this the program would carry the builder's home folder in its error messages.
export RUSTFLAGS="--remap-path-prefix=$PWD=/kotha --remap-path-prefix=$HOME=/build"
PATH="$PWD/target/zig/bin:$PATH" cargo zigbuild --release --locked --target x86_64-unknown-linux-gnu.2.35
root=$(mktemp -d); trap 'rm -rf "$root"' EXIT; chmod 755 "$root"
install -Dm755 target/x86_64-unknown-linux-gnu/release/$name "$root/usr/bin/$name"
install -Dm644 -t "$root/usr/share/$name/models" models/bn.tzf models/silero_vad.onnx
install -Dm644 assets/app.*.desktop -t "$root/usr/share/applications"
install -Dm644 "assets/$name.png" "$root/usr/share/icons/hicolor/256x256/apps/$name.png"
install -Dm644 NOTICE "$root/usr/share/doc/$name/copyright"
mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<C
Package: $name
Version: $version
Architecture: amd64
Maintainer: ${name^} authors <noreply@example.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= 2.35), pulseaudio-utils | alsa-utils | pipewire-bin, fontconfig
Recommends: fonts-noto-core
Section: utils
Priority: optional
Description: Voice typing in Bengali and English
 Press a shortcut, speak, and the text lands in the app you are using.
 Everything runs on this computer; no sound or text leaves it.
C
dpkg-deb --root-owner-group --build "$root" "dist/${name}_${version}_amd64.deb"
# For install.sh: upload it to the release together with the package.
(cd dist && sha256sum "${name}_${version}_amd64.deb" > SHA256SUMS)
