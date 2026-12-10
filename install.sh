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
# Desktop entry: the app id the Wayland screenshot portal shows and stores permission for.
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$apps"
cat > "$apps/io.github.zbyso23.ScreenCraft.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=ScreenCraft
Comment=Print Screen to PNG
Exec=$HOME/.local/bin/screencraft
Icon=applets-screenshooter
Terminal=false
NoDisplay=true
Categories=Utility;
DESKTOP
printf 'Installed: %s\n' "$apps/io.github.zbyso23.ScreenCraft.desktop"
printf 'Keyboard shortcuts and MCP clients unchanged. See README.md.\n'
