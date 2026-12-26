#!/bin/sh
# Tests scripts/install.sh with a local download and temporary folders.
# Usage: scripts/install_test.sh [path to Memorie.app]
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
source_app="${1:-$root/target/package/bundle.noindex/Memorie.app}"
[ -d "$source_app" ] || { echo "no app at $source_app; run scripts/package-macos.sh" >&2; exit 2; }
work="$(mktemp -d)"
# The installer shows real paths. In two steps: "cd" to an empty name would stay in the current folder.
work="$(cd "$work" && pwd -P)"
unset MEMORIE_HOME
trap 'rm -rf "$work"' EXIT
export HOME="$work/a home" MEMORIE_BASE="file://$work/site" MEMORIE_DEST="$work/My Apps"
mkdir "$HOME" "$work/site" "$work/bin"
app="$MEMORIE_DEST/Memorie.app"

bad() {
  echo "FAIL: $*" >&2
  cat "$work/log" >&2
  exit 1
}
install() { sh -s -- "$@" < "$root/scripts/install.sh" > "$work/log" 2>&1; }
refuses() {
  text="$1"
  shift
  if install "$@"; then bad "should refuse: $text"; fi
  grep -q "$text" "$work/log" || bad "missing message: $text"
}
clean() { [ -z "$(find "$MEMORIE_DEST" -name '.memorie-install*')" ] || bad "left files behind"; }
pack() {
  COPYFILE_DISABLE=1 tar --no-xattrs -czf "$work/site/Memorie.tar.gz" -C "$1" Memorie.app
  (cd "$work/site" && shasum -a 256 Memorie.tar.gz > Memorie.tar.gz.sha256)
}

mkdir "$work/good"
ditto --norsrc --noextattr --noqtn "$source_app" "$work/good/Memorie.app"
pack "$work/good"

install || bad "first install"
grep -qF "\"$app/Contents/MacOS/memorie\" install claude" "$work/log" || bad "no next command"
"$app/Contents/MacOS/memorie" --version > "$work/log" 2>&1 || bad "the installed program does not run"
if xattr -r "$app" | grep -q com.apple.quarantine; then bad "quarantined"; fi
[ ! -e "$HOME/.claude" ] || bad "changed Claude Code's settings"
clean
[ ! -e "$HOME/.memorie" ] || bad "made a launcher that nobody uses yet"
echo "ok: install"

touch "$app/old-copy"
install || bad "reinstall"
[ ! -e "$app/old-copy" ] || bad "the old app is still there"
clean
echo "ok: reinstall"

# Agents that already use Memorie: a link from an app of one's own, a copy from the disk image, and the old place.
bin="$HOME/.memorie/bin"
legacy="$HOME/Library/Application Support/memorie/bin"
mkdir -p "$bin" "$legacy"
ln -s /nowhere/memorie "$bin/memorie"
echo old > "$legacy/memorie"
echo /nowhere/memorie > "$legacy/memorie.origin"
mkdir "$HOME/.cursor" "$HOME/.gemini"
"$app/Contents/MacOS/memorie" install cursor > "$work/log" 2>&1 || bad "connecting an agent"
ln -sf /nowhere/memorie "$bin/memorie"
skill="$(find "$HOME" -path '*/memorie/SKILL.md' | head -n 1)"
[ -n "$skill" ] || bad "no skill to renew"
cp "$skill" "$work/skill"
echo "from an earlier version" >> "$skill"
# Earlier versions kept no record of what they installed.
find "$HOME" -name installed.json -delete
plutil -replace CFBundleShortVersionString -string 0.1.0 "$app/Contents/Info.plist"
install || bad "update"
grep -q "^Updated Memorie from 0.1.0 to " "$work/log" || bad "no update message"
grep -q "next chat" "$work/log" || bad "does not say when agents change"
if grep -q "Next, connect" "$work/log"; then bad "asks to connect again"; fi
for launcher in "$bin/memorie" "$legacy/memorie"; do
  [ "$(readlink "$launcher")" = "$app/Contents/MacOS/memorie" ] || bad "$launcher was not updated"
  "$launcher" --version > "$work/log" 2>&1 || bad "$launcher does not run"
done
[ "$(ls -A "$bin" "$legacy" | grep -c memorie)" = 4 ] || bad "left files beside the launcher"
cmp -s "$skill" "$work/skill" || bad "the skills of a connected agent were not renewed"
[ ! -e "$HOME/.claude" ] && [ -z "$(ls -A "$HOME/.gemini")" ] || bad "touched an agent that is not connected"
echo "ok: update"

chmod 500 "$bin"
install || bad "update with a launcher that cannot change"
grep -q "Open Memorie once" "$work/log" || bad "does not say that the launcher is old"
chmod 700 "$bin"
echo "ok: launcher that cannot change"

# A program with the name of the app that only waits: no window opens.
cat > "$work/wait.c" <<'C'
#include <unistd.h>
int main(void) { return (int)sleep(60); }
C
cc "$work/wait.c" -o "$app/Contents/MacOS/memorie-app"
"$app/Contents/MacOS/memorie-app" &
waiting=$!
sleep 1
install || bad "update with the app open"
grep -q "Memorie is open" "$work/log" || bad "does not say that the app is open"
kill -0 "$waiting" || bad "closed the app"
kill "$waiting"
wait "$waiting" 2>/dev/null || true
install || bad "update with the app closed"
if grep -q "Memorie is open" "$work/log"; then bad "says that a closed app is open"; fi
echo "ok: app open"

touch "$app/kept"
echo "0000  Memorie.tar.gz" > "$work/site/Memorie.tar.gz.sha256"
refuses "SHA-256"
[ -e "$app/kept" ] || bad "changed the app after a bad checksum"
echo "ok: bad checksum"

plutil -replace CFBundleName -string Other "$work/good/Memorie.app/Contents/Info.plist"
pack "$work/good"
refuses "signature"
[ -e "$app/kept" ] || bad "changed the app after a bad signature"
clean
echo "ok: bad signature"

mv "$work/site" "$work/offline"
refuses "could not download"
mv "$work/offline" "$work/site"
[ -e "$app/kept" ] || bad "changed the app without a connection"
clean
echo "ok: offline"

# The second rename fails: the old app must come back.
rm -rf "$work/good/Memorie.app"
ditto --norsrc --noextattr --noqtn "$source_app" "$work/good/Memorie.app"
pack "$work/good"
cat > "$work/bin/mv" <<'MV'
#!/bin/sh
case "$1:$2" in */new.app:*/Memorie.app) exit 1 ;; esac
exec /bin/mv "$@"
MV
chmod +x "$work/bin/mv"
# Subshells, because sh keeps a variable set in front of a function call.
if (PATH="$work/bin:$PATH"; install); then bad "should fail when the swap fails"; fi
[ -e "$app/kept" ] || bad "the old app was not restored"
clean
echo "ok: restore after a failure"

# Stopped between the two renames.
cat > "$work/bin/mv" <<'MV'
#!/bin/sh
case "$1:$2" in */new.app:*/Memorie.app) kill -TERM "$PPID"; sleep 1; exit 1 ;; esac
exec /bin/mv "$@"
MV
if (PATH="$work/bin:$PATH"; install); then bad "should fail when it is stopped"; fi
[ -e "$app/kept" ] || bad "the old app was not restored after a stop"
clean
rm "$work/bin/mv"
echo "ok: stopped"

chmod 500 "$MEMORIE_DEST"
refuses "cannot write"
chmod 700 "$MEMORIE_DEST"
[ -e "$app/kept" ] || bad "changed the app without permission"
echo "ok: no permission"

# The default folders, with a stand-in for /Applications.
mkdir "$work/system"
sed "s#:-/Applications}#:-$work/system}#" "$root/scripts/install.sh" > "$work/install.sh"
defaults() { (unset MEMORIE_DEST; sh "$work/install.sh") > "$work/log" 2>&1; }
defaults || bad "default folder"
[ -d "$work/system/Memorie.app" ] && [ ! -e "$HOME/Applications" ] || bad "did not use the default folder"
chmod 500 "$work/system"
defaults || bad "default folder that is not writable"
chmod 700 "$work/system"
[ -d "$HOME/Applications/Memorie.app" ] || bad "did not use the home folder"
grep -q "older copy" "$work/log" || bad "does not mention the other copy"
rm -rf "$work/system/Memorie.app"
defaults || bad "app in the home folder"
[ ! -e "$work/system/Memorie.app" ] || bad "added a second app"
echo "ok: default folders"

printf '#!/bin/sh\necho 14.4.1\n' > "$work/bin/sw_vers"
chmod +x "$work/bin/sw_vers"
(PATH="$work/bin:$PATH"; refuses "14.5 or later")
echo "ok: old macOS"

refuses "usage" --connect other
(MEMORIE_BASE="http://localhost"; refuses "must start with https://")
echo "ok: bad arguments"

# A stand-in program that only shows its arguments, so no settings change here.
cat > "$work/show.c" <<'C'
#include <stdio.h>
int main(int argc, char **argv) { return printf("called: %s %s\n", argv[1], argv[2]) < 0; }
C
cc "$work/show.c" -o "$work/good/Memorie.app/Contents/MacOS/memorie"
codesign --force --deep --sign - "$work/good/Memorie.app" 2>/dev/null
pack "$work/good"
install --connect claude || bad "--connect claude"
grep -q "^called: install claude$" "$work/log" || bad "--connect did not run the command"
touch "$app/kept"
echo "ok: --connect claude"

plutil -replace CFBundleIdentifier -string com.example.other "$app/Contents/Info.plist"
refuses "different app"
[ -e "$app/kept" ] || bad "changed a different app"
echo "ok: different app at the destination"
