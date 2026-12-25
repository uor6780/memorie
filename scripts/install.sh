#!/bin/sh
# Installs Memorie on macOS:
#   curl -fsSL https://getmemorie.pages.dev/install.sh | sh
# To connect Claude Code in the same step:
#   curl -fsSL https://getmemorie.pages.dev/install.sh | sh -s -- --connect claude
#
# It downloads the app, checks it, and puts it in /Applications (or ~/Applications when
# that folder is not writable). It never asks for sudo and never changes security settings.
# Without --connect it does not touch the settings of any agent.
# MEMORIE_BASE (https:// or file://) and MEMORIE_DEST (a folder) change the source and the destination.
set -eu

fail() {
  echo "memorie: $*" >&2
  exit 1
}

# Runs on every exit: puts the old app back if the new one did not get in place.
cleanup() {
  if [ -n "$old" ] && [ -d "$old" ] && [ ! -e "$app" ]; then mv "$old" "$app"; fi
  if [ -n "$stage" ]; then rm -rf "$stage"; fi
  rm -rf "$work"
}

bundle_id() {
  plutil -extract CFBundleIdentifier raw -o - "$1/Contents/Info.plist" 2>/dev/null || true
}

download() {
  curl --proto "$proto" --proto-redir "$proto" --tlsv1.2 -fsSL "$base/$1" -o "$work/$1" ||
    fail "could not download $base/$1"
}

main() {
  connect=""
  case "$#:${1:-}:${2:-}" in
    0::) ;;
    2:--connect:claude) connect=claude ;;
    *) fail "usage: install.sh [--connect claude]" ;;
  esac

  [ "$(uname -s)" = Darwin ] || fail "Memorie needs macOS 14.5 or later"
  macos="$(sw_vers -productVersion)"
  major="${macos%%.*}"
  minor="$(echo "$macos.0" | cut -d. -f2)"
  if [ "$major" -lt 14 ] || { [ "$major" -eq 14 ] && [ "$minor" -lt 5 ]; }; then
    fail "Memorie needs macOS 14.5 or later; this is $macos"
  fi

  base="${MEMORIE_BASE:-https://getmemorie.pages.dev}"
  case "$base" in
    https://*) proto="=https" ;;
    file://*) proto="=file" ;;
    *) fail "MEMORIE_BASE must start with https:// or file://" ;;
  esac

  dest="${MEMORIE_DEST:-/Applications}"
  if [ -z "${MEMORIE_DEST:-}" ] && [ ! -w "$dest" ]; then dest="$HOME/Applications"; fi
  mkdir -p "$dest"
  app="$dest/Memorie.app"
  if [ -e "$app" ] && [ "$(bundle_id "$app")" != app.memorie.desktop ]; then
    fail "$app is a different app; nothing was changed"
  fi

  old="" stage=""
  work="$(mktemp -d)"
  trap cleanup EXIT
  trap 'exit 1' HUP INT TERM

  echo "Downloading Memorie from $base"
  download Memorie.tar.gz
  download Memorie.tar.gz.sha256
  expected="$(cut -d' ' -f1 "$work/Memorie.tar.gz.sha256")"
  actual="$(shasum -a 256 "$work/Memorie.tar.gz" | cut -d' ' -f1)"
  [ "$expected" = "$actual" ] || fail "the SHA-256 of the download does not match; nothing was installed"

  mkdir "$work/new"
  tar -xzf "$work/Memorie.tar.gz" -C "$work/new" || fail "could not open the download"
  new="$work/new/Memorie.app"
  [ "$(bundle_id "$new")" = app.memorie.desktop ] || fail "the download is not Memorie; nothing was installed"
  codesign --verify --deep --strict "$new" || fail "the app's signature is not valid; nothing was installed"

  # Copy next to the destination first, so the swap is only two renames.
  stage="$(mktemp -d "$dest/.memorie-install.XXXXXX")" || fail "cannot write to $dest"
  mv "$new" "$stage/new.app" || fail "could not copy the app to $dest"
  if [ -e "$app" ]; then
    old="$stage/old.app"
    mv "$app" "$old" || fail "could not replace $app"
  fi
  mv "$stage/new.app" "$app" || fail "could not install $app"

  echo "Installed: $app"
  program="$app/Contents/MacOS/memorie"
  if [ "$connect" = claude ]; then
    "$program" install claude </dev/null
    echo "To undo the connection: \"$program\" uninstall claude"
  else
    echo
    echo "Next, connect Claude Code:"
    echo "  \"$program\" install claude"
    echo "That command changes Claude Code's settings; \"uninstall claude\" undoes it."
  fi
}

main "$@"
