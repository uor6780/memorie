#!/bin/sh
# Tests scripts/install.sh with a local download and temporary folders.
# Usage: scripts/install_test.sh [path to Memorie.app]
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
source_app="${1:-$root/target/package/Memorie.app}"
[ -d "$source_app" ] || { echo "no app at $source_app; run scripts/package-macos.sh" >&2; exit 2; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export HOME="$work/home" MEMORIE_BASE="file://$work/site" MEMORIE_DEST="$work/My Apps"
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
echo "ok: install"

touch "$app/old-copy"
install || bad "reinstall"
[ ! -e "$app/old-copy" ] || bad "the old app is still there"
clean
echo "ok: reinstall"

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
