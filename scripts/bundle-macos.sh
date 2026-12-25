#!/bin/sh
# Builds target/bundle.noindex/Memorie.app with both binaries inside.
# Spotlight skips folders that end in .noindex, so a search for Memorie finds only the installed app.
# Usage: scripts/bundle-macos.sh [debug|release]
# MEMORIE_SIGN_IDENTITY names a Developer ID certificate to sign with; without it the signature is ad hoc.
# MEMORIE_TARGETS names the Rust targets to join in one app, such as "aarch64-apple-darwin x86_64-apple-darwin".
set -eu

profile="${1:-release}"
root="$(cd "$(dirname "$0")/.." && pwd)"
target="${CARGO_TARGET_DIR:-$root/target}"
bundle="$target/bundle.noindex/Memorie.app"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)"
targets="${MEMORIE_TARGETS:-}"
# The page needs the light-dark() colours of the web view in macOS 14.5.
export MACOSX_DEPLOYMENT_TARGET=14.5
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cd "$root"
set --
for name in $targets; do set -- "$@" --target "$name"; done
case "$profile" in
  release)
    # Keeps the paths of this computer out of the binaries.
    RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build" \
      cargo build --release --locked -p cli -p app "$@"
    ;;
  debug) cargo build -p cli -p app "$@" ;;
  *) echo "usage: scripts/bundle-macos.sh [debug|release]" >&2; exit 2 ;;
esac

contents="$work/Memorie.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
for program in memorie memorie-app; do
  if [ -z "$targets" ]; then
    cp "$target/$profile/$program" "$contents/MacOS/"
  else
    set --
    for name in $targets; do set -- "$@" "$target/$name/$profile/$program"; done
    lipo -create "$@" -output "$contents/MacOS/$program"
  fi
done

# The mark on a white rounded tile, with the margins macOS icons have.
{
  printf '%s' '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">'
  printf '%s' '<rect x="100" y="100" width="824" height="824" rx="185" fill="#fff" stroke="#d9d9d9" stroke-width="2"/>'
  # The mark turns white on dark systems; the tile is always white.
  sed -e 's/@media(prefers-color-scheme:dark){[^}]*}}//' \
    -e 's/<svg /<svg x="232" y="232" width="560" height="560" /' "$root/design/brand/memorie-mark.svg"
  printf '%s' '</svg>'
} > "$work/icon.svg"
sips -s format png "$work/icon.svg" --out "$work/icon.png" >/dev/null
mkdir "$work/icon.iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$work/icon.png" --out "$work/icon.iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$work/icon.png" --out "$work/icon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$work/icon.iconset" -o "$contents/Resources/Memorie.icns"

cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Memorie</string>
  <key>CFBundleDisplayName</key><string>Memorie</string>
  <key>CFBundleIdentifier</key><string>app.memorie.desktop</string>
  <key>CFBundleExecutable</key><string>memorie-app</string>
  <key>CFBundleIconFile</key><string>Memorie</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist" >/dev/null
cp "$root/LICENSE" "$root/docs/THIRD_PARTY.md" "$contents/Resources/"

if [ -n "${MEMORIE_SIGN_IDENTITY:-}" ]; then
  # Notarization needs the hardened runtime and a timestamp; the inner program is signed first.
  for signed in "$contents/MacOS/memorie" "$work/Memorie.app"; do
    codesign --force --options runtime --timestamp --sign "$MEMORIE_SIGN_IDENTITY" "$signed"
  done
else
  # An ad hoc signature is needed to run on Apple silicon; it carries no identity.
  codesign --force --deep --sign - "$work/Memorie.app"
fi

mkdir -p "${bundle%/*}"
rm -rf "$bundle"
mv "$work/Memorie.app" "$bundle"
if [ -d "$target/Memorie.app" ]; then
  echo "An earlier build is still in $target/Memorie.app, where Spotlight finds it; delete it." >&2
fi
echo "$bundle"
