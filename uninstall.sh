#!/bin/sh
set -eu
cd "$(dirname "$0")"
unit="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/screencraft.service"
if [ -e "$unit" ] || [ -L "$unit" ]; then
  if [ -L "$unit" ] || ! cmp -s screencraft.service "$unit"; then
    printf 'Existing custom service left untouched: %s\n' "$unit" >&2
    exit 1
  fi
  # Do not silently leave a running/enabled service after removing its executable.
  if ! systemctl --user disable --now screencraft.service; then
    printf 'Could not disable/stop service. Run in the owning user session, then retry.\n' >&2
    exit 1
  fi
  rm -f -- "$unit"
  systemctl --user daemon-reload || printf 'Warning: systemctl --user daemon-reload failed.\n' >&2
fi
rm -f -- "$HOME/.local/bin/screencraft" "$HOME/.local/bin/screencraft-mcp" \
  "${XDG_DATA_HOME:-$HOME/.local/share}/applications/io.github.zbyso23.ScreenCraft.desktop"
printf 'Executables removed. Configuration, screenshots, shortcuts, MCP client settings and portal permissions were not changed.\n'
