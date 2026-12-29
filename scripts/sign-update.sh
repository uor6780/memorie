#!/bin/sh
# Makes dist/latest.json and dist/latest.json.sig from dist/Memorie.tar.gz, so installed apps can update themselves.
# Usage: scripts/sign-update.sh
# The private key is at ~/.config/memorie-release/update.key, and scripts/keep-key.sh keeps a copy: without it, installed apps cannot update.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
packed="$(tar -xzOf dist/Memorie.tar.gz Memorie.app/Contents/Info.plist | plutil -extract CFBundleShortVersionString raw -o - -)"
[ "$packed" = "$version" ] || { echo "dist/Memorie.tar.gz is $packed and Cargo.toml says $version" >&2; exit 1; }
cargo run --quiet --locked -p update --example sign -- dist
