#!/bin/sh
set -eu
cd "$(dirname "$0")"
# Prefer a local release build, then the included executables, else build.
if [ -x target/release/screencraft ] && [ -x target/release/screencraft-mcp ]; then src=target/release
elif [ -x bin/screencraft ] && [ -x bin/screencraft-mcp ]; then src=bin
else ./build.sh; src=target/release; fi
mkdir -p "$HOME/.local/bin"
for b in screencraft screencraft-mcp; do
  install -m 755 "$src/$b" "$HOME/.local/bin/$b"
  printf 'Installed: %s\n' "$HOME/.local/bin/$b"
done
printf 'Keyboard shortcuts and MCP clients unchanged. See README.md.\n'
