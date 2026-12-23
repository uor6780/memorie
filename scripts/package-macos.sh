#!/bin/sh
# Builds dist/Memorie.dmg, with the app for Apple silicon and Intel, and its SHA-256 file.
# Usage: scripts/package-macos.sh
# Needs both Rust targets: rustup target add aarch64-apple-darwin x86_64-apple-darwin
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

"$root/scripts/bundle-macos.sh" release
mkdir "$work/image"
ditto --norsrc --noextattr --noqtn "$CARGO_TARGET_DIR/Memorie.app" "$work/image/Memorie.app"
ln -s /Applications "$work/image/Applications"
codesign --verify --deep --strict "$work/image/Memorie.app"

# Nothing in a release may show the builder's home folder.
if grep -rlaF "$HOME" "$work/image/Memorie.app"; then
  echo "these files show the home folder of this computer" >&2
  exit 1
fi

hdiutil create -quiet -volname Memorie -srcfolder "$work/image" -fs HFS+ -format ULMO "$work/Memorie.dmg"
hdiutil verify -quiet "$work/Memorie.dmg"
mkdir -p "$dist"
mv -f "$work/Memorie.dmg" "$dist/Memorie.dmg"
cd "$dist"
shasum -a 256 Memorie.dmg > Memorie.dmg.sha256
echo "$dist/Memorie.dmg"
