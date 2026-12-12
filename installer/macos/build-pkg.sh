#!/bin/sh
# Builds dist/SastaDocker-macos-<arch>.pkg: `docker`, `docker-gui` and the VM's engine in /usr/local/bin, and the
# app in /Applications (so it shows in Launchpad). Runs on a Mac (sips, iconutil, pkgbuild), from the repository root.
# Usage: installer/macos/build-pkg.sh <aarch64|x86_64> <version> <folder with docker, docker-gui, docker-linux-<arch>>
set -eu
ARCH=$1 VERSION=$2 BIN=$3
ROOT=build/pkgroot-$ARCH
rm -rf "$ROOT" build/icon.iconset
mkdir -p "$ROOT/usr/local/bin" dist build/icon.iconset
cp "$BIN/docker" "$BIN/docker-gui" "$BIN/docker-linux-$ARCH" "$ROOT/usr/local/bin/"
chmod 755 "$ROOT/usr/local/bin/"*

APP="$ROOT/Applications/Sasta Docker.app/Contents"
mkdir -p "$APP/MacOS" "$APP/Resources"
sed "s/@VERSION@/$VERSION/" installer/macos/Info.plist > "$APP/Info.plist"
cp installer/macos/sasta-docker "$APP/MacOS/sasta-docker"
chmod 755 "$APP/MacOS/sasta-docker"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/mark.png --out build/icon.iconset/icon_${s}x${s}.png >/dev/null
  [ $s = 512 ] || sips -z $((s * 2)) $((s * 2)) assets/mark.png --out build/icon.iconset/icon_${s}x${s}@2x.png >/dev/null
done
iconutil -c icns build/icon.iconset -o "$APP/Resources/icon.icns"

# without this, Installer "relocates" the app to wherever another copy with the same id sits
pkgbuild --analyze --root "$ROOT" build/components.plist
plutil -replace 0.BundleIsRelocatable -bool NO build/components.plist
pkgbuild --root "$ROOT" --component-plist build/components.plist --identifier dev.sasta.docker --version "$VERSION" --install-location / "dist/SastaDocker-macos-$ARCH.pkg"
