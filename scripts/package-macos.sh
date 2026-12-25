#!/bin/sh
# Builds dist/Memorie.dmg and dist/Memorie.tar.gz, with the app for Apple silicon and Intel, and their SHA-256 files.
# Usage: scripts/package-macos.sh
# Needs both Rust targets: rustup target add aarch64-apple-darwin x86_64-apple-darwin
# MEMORIE_SIGN_IDENTITY signs with a Developer ID certificate; without it the signature is ad hoc.
# Apple also notarizes a signed build when these three are set, from an App Store Connect API key:
# MEMORIE_NOTARY_KEY (path of the .p8 file), MEMORIE_NOTARY_KEY_ID and MEMORIE_NOTARY_ISSUER.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
dist="$root/dist"
# Its own build folder, so the app in target/ stays as it is.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/package}"
export MEMORIE_TARGETS="${MEMORIE_TARGETS:-aarch64-apple-darwin x86_64-apple-darwin}"
# A smaller program, at the cost of a slower build.
export CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Sends a file to Apple and waits; notarytool can end well with a rejected file, so read the status.
notarize() {
  xcrun notarytool submit "$1" --wait --key "$MEMORIE_NOTARY_KEY" --key-id "$MEMORIE_NOTARY_KEY_ID" \
    --issuer "$MEMORIE_NOTARY_ISSUER" | tee "$work/notary.log"
  grep -q "status: Accepted" "$work/notary.log" || { echo "Apple did not notarize $1" >&2; exit 1; }
}
identity="${MEMORIE_SIGN_IDENTITY:-}"
notary=""
if [ -n "$identity" ] && [ -n "${MEMORIE_NOTARY_KEY:-}" ]; then notary=yes; fi

"$root/scripts/bundle-macos.sh" release
mkdir "$work/image"
ditto --norsrc --noextattr --noqtn "$CARGO_TARGET_DIR/bundle.noindex/Memorie.app" "$work/image/Memorie.app"
ln -s /Applications "$work/image/Applications"
codesign --verify --deep --strict "$work/image/Memorie.app"
for program in memorie memorie-app; do
  for name in $MEMORIE_TARGETS; do
    case "$name" in aarch64-*) arch=arm64 ;; *) arch=x86_64 ;; esac
    lipo "$work/image/Memorie.app/Contents/MacOS/$program" -verify_arch "$arch" ||
      { echo "$program does not run on $arch" >&2; exit 1; }
  done
done

# Nothing in a release may show the builder's home folder.
if grep -rlaF "$HOME" "$work/image/Memorie.app"; then
  echo "these files show the home folder of this computer" >&2
  exit 1
fi

if [ -n "$notary" ]; then
  ditto -c -k --keepParent "$work/image/Memorie.app" "$work/Memorie.zip"
  notarize "$work/Memorie.zip"
  xcrun stapler staple "$work/image/Memorie.app"
fi

COPYFILE_DISABLE=1 tar --no-xattrs -czf "$work/Memorie.tar.gz" -C "$work/image" Memorie.app
hdiutil create -quiet -volname Memorie -srcfolder "$work/image" -fs HFS+ -format ULMO "$work/Memorie.dmg"
if [ -n "$identity" ]; then codesign --timestamp --sign "$identity" "$work/Memorie.dmg"; fi
if [ -n "$notary" ]; then
  notarize "$work/Memorie.dmg"
  xcrun stapler staple "$work/Memorie.dmg"
fi
hdiutil verify -quiet "$work/Memorie.dmg"
mkdir -p "$dist"
mv -f "$work/Memorie.dmg" "$work/Memorie.tar.gz" "$dist/"
cd "$dist"
for file in Memorie.dmg Memorie.tar.gz; do
  shasum -a 256 "$file" > "$file.sha256"
  echo "$dist/$file"
done
