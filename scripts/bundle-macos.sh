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

# The tree over the product's own lines, drawn by design/brand/icon.mjs. The app shows the dark one while the
# computer is dark (crates/app/src/dock.rs).
make_icon() { # theme, name
  set="$work/$2.iconset"
  mkdir "$set"
  for drawing in "" -128 -32 -16; do
    sips -s format png "$root/design/brand/icon/$1$drawing.svg" --out "$work/$1$drawing.png" >/dev/null
  done
  for size in 16 32 64 128 256 512 1024; do
    case "$size" in
      16) drawing=-16 ;;
      32) drawing=-32 ;;
      64 | 128) drawing=-128 ;;
      *) drawing="" ;;
    esac
    sips -z "$size" "$size" "$work/$1$drawing.png" --out "$work/size.png" >/dev/null
    case "$size" in 64 | 1024) ;; *) cp "$work/size.png" "$set/icon_${size}x${size}.png" ;; esac
    half=$((size / 2))
    case "$size" in 16 | 128) ;; *) cp "$work/size.png" "$set/icon_${half}x${half}@2x.png" ;; esac
  done

  iconutil -c icns "$set" -o "$contents/Resources/$2.icns"
}
make_icon light Memorie
make_icon dark Memorie-dark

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
