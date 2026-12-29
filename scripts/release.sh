#!/bin/sh
# Releases Memorie from this Mac, in one command and without questions.
# Usage: scripts/release.sh [version]      without a version, it raises the last number
#        scripts/release.sh --dry-run ...  does every step up to the site's folder, publishes nothing and puts the version back
#        scripts/release.sh --built        publishes what the last --dry-run made, if nothing changed since
# It raises the version, tests, builds, signs, makes the site, publishes it and checks what the address serves.
# A failure before the end puts the version back, so it can be run again. When the site serves the new files, the commit
# and the tag go to GitHub, where .github/workflows/release.yml makes the release of the tag with its own build.
# Run it on a clean main. It needs both Rust targets, Node.js, the release key and a wrangler that is logged in.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
address=https://getmemorie.pages.dev
project=getmemorie
cd "$root"

fail() { echo "release: $*" >&2; exit 1; }
step() { echo "== $* ($(date +%H:%M:%S))"; }

site="$root/dist/site"
# The version and the commit that dist/ was made from, written when it is whole.
made="$root/dist/made"
dry="" built=""
case "${1:-}" in
  --dry-run) dry=yes; shift ;;
  --built) built=yes; shift ;;
esac
{ [ $# -le 1 ] && { [ -z "$built" ] || [ $# -eq 0 ]; }; } || fail "usage: scripts/release.sh [--dry-run] [version], or scripts/release.sh --built"
if [ -n "$built" ]; then
  [ -f "$made" ] && [ "$(cut -d' ' -f2 "$made")" = "$(git rev-parse HEAD)" ] || fail "nothing is built from this commit; run it without --built"
  set -- "$(cut -d' ' -f1 "$made")"
fi

now="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
next="${1:-${now%.*}.$((${now##*.} + 1))}"
echo "$next" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || fail "$next is not a version such as 1.2.3"
newest="$(printf '%s\n%s\n' "$now" "$next" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)"
[ "$next" != "$now" ] && [ "$newest" = "$next" ] || fail "$next is not newer than $now"

# Everything that can be missing is looked for before the long part.
[ -z "$(git status --porcelain)" ] || fail "commit your changes first"
[ "$(git branch --show-current)" = main ] || fail "releases come from main"
[ -z "$(git tag -l "v$next")" ] || fail "the tag v$next is already there"
[ -f "$HOME/.config/memorie-release/update.key" ] || fail "the release key is not on this computer"
if [ -z "$dry" ]; then
  git fetch --quiet origin main
  git merge-base --is-ancestor origin/main HEAD || fail "main is behind origin"
  npx --yes wrangler whoami >/dev/null 2>&1 || fail "wrangler is not logged in: npx wrangler login"
fi

work="$(mktemp -d)"
published=""
finish() {
  if [ -z "$published" ]; then git checkout --quiet HEAD -- Cargo.toml Cargo.lock; fi
  rm -rf "$work"
}
trap finish EXIT
trap 'exit 1' HUP INT TERM

step "Memorie $now to $next"
sed "s/^version = \"$now\"\$/version = \"$next\"/" Cargo.toml > "$work/Cargo.toml"
cat "$work/Cargo.toml" > Cargo.toml
cargo update --quiet --workspace --offline

if [ -z "$built" ]; then
  rm -f "$made"
  step "Tests"
  MEMORIE_HOME="$work/memory" cargo test --quiet --workspace --locked

  step "Build"
  scripts/package-macos.sh
  scripts/install_test.sh

  step "Signature and site"
  scripts/sign-update.sh
  cp scripts/install.sh dist/
  node site/tools/publish.mjs "$address" "$site"
  echo "$next $(git rev-parse HEAD)" > "$made"
fi
if [ -n "$dry" ]; then
  echo "Memorie $next is ready. Nothing was published. To publish it: scripts/release.sh --built"
  exit 0
fi

step "Publish"
npx --yes wrangler pages deploy "$site" --project-name "$project" --branch main

step "Check $address"
sum() { shasum -a 256 "$1" | cut -d' ' -f1; }
for name in latest.json latest.json.sig Memorie.tar.gz Memorie.tar.gz.sha256 Memorie.dmg Memorie.dmg.sha256 install.sh; do
  tries=0
  # The new files take a moment to reach every server.
  until curl -fsSL -H 'Cache-Control: no-cache' "$address/$name" -o "$work/live" && [ "$(sum "$work/live")" = "$(sum "$site/$name")" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 24 ] || fail "$address/$name is not the file of $next. Nothing was sent to GitHub; run it again"
    sleep 5
  done
  echo "$name $(sum "$work/live")"
done

step "Source"
published=yes
git commit --quiet -m "Memorie $next" -- Cargo.toml Cargo.lock
git tag "v$next"
git push --quiet --atomic origin main "v$next"
echo "Memorie $next is out: $address"
