#!/bin/sh
set -eu
rm -f -- "$HOME/.local/bin/screencraft" "$HOME/.local/bin/screencraft-mcp" \
  "${XDG_DATA_HOME:-$HOME/.local/share}/applications/io.github.zbyso23.ScreenCraft.desktop"
printf 'Executables removed. Configuration, screenshots, shortcuts, MCP client settings and portal permissions were not changed.\n'
