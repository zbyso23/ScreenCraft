#!/bin/sh
set -eu
cd "$(dirname "$0")"
# Prefer the included executable if no local release build exists.
if [ -x target/release/screencraft ]; then src=target/release/screencraft
elif [ -x bin/screencraft ]; then src=bin/screencraft
else ./build.sh; src=target/release/screencraft; fi
mkdir -p "$HOME/.local/bin"
install -m 755 "$src" "$HOME/.local/bin/screencraft"
printf 'Installed: %s\n' "$HOME/.local/bin/screencraft"
printf 'Keyboard shortcuts unchanged. See README.md.\n'
