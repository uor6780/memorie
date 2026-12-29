#!/bin/sh
# Keeps a copy of the key that signs the updates, or brings it back on a new computer: `scripts/keep-key.sh APP`.
# scripts/release.sh runs it each time. The copy is in the iCloud Drive of whoever releases, never in the repository.
set -eu
umask 077
app="$1"
key="$HOME/.config/$app-release/update.key"
cloud="$HOME/Library/Mobile Documents/com~apple~CloudDocs"
copy="$cloud/App release keys/$app.key"

# Beside the target and then a change of name, so there is never half a key.
put() {
    mkdir -p "$(dirname "$2")"
    cp "$1" "$2.new.$$"
    cmp -s "$1" "$2.new.$$" || { echo "could not copy the release key" >&2; exit 1; }
    mv -n "$2.new.$$" "$2"
}

if [ ! -d "$cloud" ]; then
    [ -f "$key" ] || { echo "the release key of $app is not on this computer" >&2; exit 1; }
    echo "there is no iCloud Drive here: the release key of $app has no copy" >&2
elif [ -f "$key" ] && [ -f "$copy" ]; then
    # Neither is overwritten: only one of them can update the apps that people have.
    cmp -s "$key" "$copy" || { echo "the release key of $app and its copy differ; nothing was changed" >&2; exit 1; }
elif [ -f "$key" ]; then
    put "$key" "$copy"
    echo "the release key of $app has a copy in iCloud Drive"
elif [ -f "$copy" ]; then
    put "$copy" "$key"
    echo "the release key of $app came back from iCloud Drive"
else
    echo "there is no release key of $app, here or in iCloud Drive" >&2
    exit 1
fi
