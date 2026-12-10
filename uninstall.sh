#!/bin/sh
set -eu
rm -f -- "$HOME/.local/bin/screencraft" "$HOME/.local/bin/screencraft-mcp"
printf 'Executables removed. Configuration, screenshots, shortcuts and MCP client settings were not changed.\n'
