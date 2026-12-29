#!/bin/sh
# Installs Memorie on macOS:
#   curl -fsSL https://getmemorie.pages.dev/install.sh | sh
# To connect Claude Code in the same step:
#   curl -fsSL https://getmemorie.pages.dev/install.sh | sh -s -- --connect claude
#
# It downloads the app, checks it, and puts it in /Applications (or ~/Applications when
# that folder is not writable). It never asks for sudo and never changes security settings.
# Without --connect it does not connect any agent.
# Run it again to update: the command that agents run (~/.memorie/bin/memorie) is pointed to the new app, and what
# Memorie wrote for the agents you connected before is brought up to date, with the choices you made then.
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
  if [ -n "$draft" ]; then rm -f "$draft"; fi
  rm -rf "$work"
}

info() {
  plutil -extract "$2" raw -o - "$1/Contents/Info.plist" 2>/dev/null || true
}

download() {
  curl --proto "$proto" --proto-redir "$proto" --tlsv1.2 --connect-timeout 20 --speed-limit 1 --speed-time 60 \
    --retry 3 -fsSL "$base/$1" -o "$work/$1" ||
    fail "could not download $base/$1; nothing was changed"
}

# Points a command that agents already run to the new app, in one step, as opening the app does.
refresh() {
  if [ ! -L "$1" ] && [ ! -f "$1" ]; then return 0; fi
  updated=yes
  draft="$1.$$.tmp"
  if ln -s "$program" "$draft" && mv -f "$draft" "$1"; then
    rm -f "$1.origin"
  else
    echo "Could not update $1. Open Memorie once, so agents use the new version."
  fi
  draft=""
}

# Brings the settings and skills of the agents that are already connected up to date. No other agent is touched.
renew() {
  # From an empty folder, because a project may have its own connections.
  (cd "$work" && "$program" agents </dev/null) > "$work/agents" 2>/dev/null || return 0
  if grep -q '  ready in every project$' "$work/agents"; then renewed=yes; fi
  # It knows what the person removed on purpose, which stays out.
  if (cd "$work" && "$program" install --repair </dev/null) > "$work/renewed" 2>&1; then
    grep -v '^Nothing to repair' "$work/renewed" || true
  else
    cat "$work/renewed"
    echo "To try again: \"$program\" install --repair"
  fi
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

  other=""
  dest="${MEMORIE_DEST:-/Applications}"
  if [ -z "${MEMORIE_DEST:-}" ]; then
    # An app already in the home folder is updated there, instead of adding a second one.
    if [ ! -w "$dest" ] || { [ ! -e "$dest/Memorie.app" ] && [ -e "$HOME/Applications/Memorie.app" ]; }; then
      if [ -e "$dest/Memorie.app" ]; then other="$dest/Memorie.app"; fi
      dest="$HOME/Applications"
    fi
  fi
  mkdir -p "$dest" || fail "cannot create $dest"
  # Agents get this path, so it must not depend on the current folder.
  dest="$(CDPATH="" cd "$dest" && pwd -P)" || fail "cannot open $dest"
  [ -w "$dest" ] || fail "cannot write to $dest; nothing was changed"
  app="$dest/Memorie.app"
  before=""
  if [ -e "$app" ]; then
    [ "$(info "$app" CFBundleIdentifier)" = app.memorie.desktop ] ||
      fail "$app is a different app; nothing was changed"
    before="$(info "$app" CFBundleShortVersionString)"
  fi

  old="" stage="" draft="" updated="" renewed=""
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
  [ "$(info "$new" CFBundleIdentifier)" = app.memorie.desktop ] || fail "the download is not Memorie; nothing was installed"
  codesign --verify --deep --strict "$new" || fail "the app's signature is not valid; nothing was installed"

  # Copy next to the destination first, so the swap is only two renames.
  stage="$(mktemp -d "$dest/.memorie-install.XXXXXX")" || fail "cannot write to $dest"
  mv "$new" "$stage/new.app" || fail "could not copy the app to $dest"
  if [ -e "$app" ]; then
    old="$stage/old.app"
    mv "$app" "$old" || fail "could not replace $app"
  fi
  mv "$stage/new.app" "$app" || fail "could not install $app"

  version="$(info "$app" CFBundleShortVersionString)"
  if [ -n "$before" ] && [ "$before" != "$version" ]; then
    echo "Updated Memorie from $before to $version: $app"
  else
    echo "Installed Memorie $version: $app"
  fi
  # What an install or an update that was killed left behind. A recent one may still be at work.
  find "$dest" -maxdepth 1 \( -name '.memorie-install.*' -o -name '.memorie-update.*' \) -mmin +60 -exec rm -rf {} + 2>/dev/null || true
  if [ -n "$other" ]; then echo "An older copy is still at $other; an administrator can delete it."; fi

  program="$app/Contents/MacOS/memorie"
  refresh "${MEMORIE_HOME:-$HOME/.memorie}/bin/memorie"
  # The settings that version 0.1.0 wrote may name this one.
  refresh "${MEMORIE_HOME:-$HOME/Library/Application Support/memorie}/bin/memorie"
  # Read in full first: a quick grep would close the pipe on ps.
  running="$(ps -axo comm=)"
  case "$running" in
    *"$app/Contents/MacOS/memorie-app"*) echo "Memorie is open: quit it and open it again to see the new version." ;;
  esac

  if [ -n "$updated" ]; then renew; fi
  if [ "$connect" = claude ]; then
    "$program" install claude </dev/null
    echo "To undo the connection: \"$program\" uninstall claude"
  elif [ -n "$renewed" ]; then
    echo "Your agents use this version from their next chat. There is nothing else to do."
  else
    echo "Next, connect Claude Code:"
    echo "  \"$program\" install claude"
    echo "That command changes Claude Code's settings; \"uninstall claude\" undoes it."
  fi
}

main "$@"
