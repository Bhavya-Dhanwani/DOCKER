#!/bin/sh
# Installs dist/SastaDocker-macos-<arch>.pkg on this Mac, starts the app, updates an old engine and uninstalls it all.
# For a build machine: it needs passwordless sudo. Lima is a stand-in here (build machines cannot run VMs).
set -eu
PKG=$1
T=$(mktemp -d); export FAKE="$T"
DATA="$HOME/Library/Application Support/dev.sasta.docker.app"
fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "ok: $*"; }

mkdir "$T/bin"
cat > "$T/bin/limactl" <<'L'
#!/bin/sh
# list/start/stop/delete on a file; `shell` stores the engine it is sent and answers for it
echo "$*" >> "$FAKE/log"
case "$1" in
  list) [ -e "$FAKE/vm" ] || exit 0; case "$*" in *Status*) echo Running ;; *) echo rust-docker ;; esac ;;
  start | create) touch "$FAKE/vm" ;;
  delete) rm -f "$FAKE/vm" ;;
  shell) case "$*" in *"cat >"*) cat > "$FAKE/engine" ;; *) echo "forwarded: $*" ;; esac ;;
esac
L
chmod 755 "$T/bin/limactl"
export PATH="$T/bin:$PATH"
touch "$T/vm"
mkdir -p "$HOME/.local/share/rust-docker"; echo old > "$HOME/.local/share/rust-docker/marker" # what 0.2.0 left

sudo installer -pkg "$PKG" -target /
APP="/Applications/Sasta Docker.app"
codesign --verify --deep --strict "$APP" && ok "app signature"
[ "$(readlink /usr/local/bin/docker)" = "$APP/Contents/MacOS/docker" ] || fail "docker is not a link into the app"
/usr/local/bin/docker --version

/usr/local/bin/docker login --list
cmp "$T/engine" "$APP"/Contents/Resources/docker-linux-* && ok "an engine from an older version is replaced"
[ -e "$DATA/marker" ] || fail "data was not moved"
ok "data moved to Application Support"
rm "$T/engine"; /usr/local/bin/docker login --list
[ ! -e "$T/engine" ] || fail "the engine is copied every time"
ok "an engine of this version is left alone"

open "$APP" # by path: macOS may not know a new app by its name yet
sleep 8
pgrep -x docker-gui >/dev/null || fail "the app does not stay open"
ok "the app opens"
screencapture -x dist/app.png 2>/dev/null || true
pkill -x docker-gui; sleep 1; touch "$T/vm"

# root needs no password dialog
sudo env "PATH=$PATH" "HOME=$HOME" "FAKE=$FAKE" /usr/local/bin/docker uninstall --yes > "$T/out" 2>&1 || { cat "$T/out"; fail "uninstall"; }
cat "$T/out"
grep -q "^100% " "$T/out" || fail "no 100%"
for f in "$APP" /usr/local/bin/docker /usr/local/bin/docker-gui "$DATA" "$T/vm" "$HOME/.local/share/rust-docker"; do
  if [ -e "$f" ] || [ -L "$f" ]; then fail "$f is still there"; fi
done
if pkgutil --pkgs | grep -q dev.sasta.docker; then fail "the package is still registered"; fi
ok "everything is uninstalled"
rm -rf "$T"
