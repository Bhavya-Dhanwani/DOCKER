#!/bin/sh
# Builds dist/SastaDocker-macos-<arch>.pkg: Sasta Docker.app with every program inside it, and links to `docker` and
# `docker-gui` in /usr/local/bin. Runs on a Mac (sips, iconutil, pkgbuild), from the repository root.
# Usage: installer/macos/build-pkg.sh <aarch64|x86_64> <version> <folder with docker, docker-gui, docker-linux-<arch>>
set -eu
ARCH=$1 VERSION=$2 BIN=$3
ROOT=build/pkgroot-$ARCH
rm -rf "$ROOT" build/icon.iconset
APP="$ROOT/Applications/Sasta Docker.app"
mkdir -p "$ROOT/usr/local/bin" "$APP/Contents/MacOS" "$APP/Contents/Resources" dist build/icon.iconset
cp "$BIN/docker" "$BIN/docker-gui" "$APP/Contents/MacOS/"
cp "$BIN/docker-linux-$ARCH" "$APP/Contents/Resources/"
chmod 755 "$APP/Contents/MacOS/"* "$APP/Contents/Resources/"*
for p in docker docker-gui; do ln -s "/Applications/Sasta Docker.app/Contents/MacOS/$p" "$ROOT/usr/local/bin/$p"; done
sed "s/@VERSION@/$VERSION/" installer/macos/Info.plist > "$APP/Contents/Info.plist"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/macos-icon.png --out build/icon.iconset/icon_${s}x${s}.png >/dev/null
  sips -z $((s * 2)) $((s * 2)) assets/macos-icon.png --out build/icon.iconset/icon_${s}x${s}@2x.png >/dev/null
done
iconutil -c icns build/icon.iconset -o "$APP/Contents/Resources/icon.icns"
# no developer certificate: an ad-hoc signature over the whole app (Apple silicon runs nothing unsigned)
codesign --force --deep --sign - "$APP"
codesign --verify --deep --strict "$APP"

# without this, Installer "relocates" the app to wherever another copy with the same id sits
pkgbuild --analyze --root "$ROOT" build/components.plist
plutil -replace 0.BundleIsRelocatable -bool NO build/components.plist
pkgbuild --root "$ROOT" --component-plist build/components.plist --identifier dev.sasta.docker --version "$VERSION" --install-location / "dist/SastaDocker-macos-$ARCH.pkg"
