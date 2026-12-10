#!/bin/sh
set -eu
cd "$(dirname "$0")"
service=false
case "$#" in
  0) ;;
  1) [ "$1" = --service ] || { echo 'Usage: ./install.sh [--service]' >&2; exit 2; }; service=true ;;
  *) echo 'Usage: ./install.sh [--service]' >&2; exit 2 ;;
esac
unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
unit="$unit_dir/screencraft.service"
if $service && { [ -e "$unit" ] || [ -L "$unit" ]; }; then
  if [ -L "$unit" ] || ! cmp -s screencraft.service "$unit"; then
    echo "Refusing to overwrite existing service: $unit" >&2; exit 1
  fi
fi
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
if $service; then
  mkdir -p "$unit_dir"
  if [ ! -e "$unit" ]; then
    (set -C; umask 022; cat screencraft.service > "$unit")
  fi
  printf 'Installed optional service: %s\n' "$unit"
  printf 'To enable it in your X11 graphical session: systemctl --user daemon-reload; systemctl --user enable --now screencraft.service\n'
fi
printf 'Desktop keyboard shortcuts and MCP clients unchanged. See README.md.\n' 
