# ScreenCraft roadmap

## 0.1

- [x] Ověřit nahraný Rust stable skutečným programem.
- [x] CLI a INI/XDG.
- [x] X11 capture, monitor selection, pixel conversion, kurzor.
- [x] Streamovaný PNG a atomická no-clobber storage.
- [x] Procedurální FM zvuk a ALSA.
- [x] Offline build, fmt, Clippy, debug/release testy.
- [x] Xvfb integrace a čtyři benchmarky.
- [x] Instalace/odinstalace do izolovaného HOME.
- [x] Dokumentace, ZIP a stripped ELF.
- [ ] Cílový Ubuntu 24.04 Xorg smoke test, fyzický multi-monitor, GNOME hotkey, reálný zvuk.
- [ ] Ověřit N4020, skutečnou latenci na reprezentativních desktopech, rotované/škálované výstupy.

## 0.2

- [x] Uložená výstupní složka (`--set-dir`, MCP `set_directory`), vytvoření při chybějící složce.
- [x] Výřez: `crop=` v konfiguraci, `--crop`, `--full`, `--clear-crop`.
- [x] Interaktivní výběr výřezu `--set-crop`: nový / posun / změna velikosti / klávesnice / potvrzení / zrušení.
- [x] Interaktivní výběr okna `--window`.
- [x] MCP server `screencraft-mcp` (stdio): screenshot, výřez, seznam oken, snímek okna, info o obrazovce.
- [x] Xvfb testy overlaye řízené XTest a MCP relace end-to-end.
- [ ] Smoke test na GNOME Xorg: overlay nad skutečným WM a compositorem, GNOME CSD okna (_GTK_FRAME_EXTENTS), aktivace okna přes _NET_ACTIVE_WINDOW, HiDPI.
- [ ] Popisky overlaye v UTF-8 (Xft/fontset) místo Latin-1 core fontu.

## Později (bez automatického rozšíření scope)

- Wayland pouze pokud existuje podporovaný a autorizovaný postup splňující primary-monitor a no-dialog požadavky. Zvážit portal/PipeWire s explicitní konfigurací, nikoli obcházení oprávnění.
- XShm capture pouze pokud skutečné N4020 benchmarky prokážou přínos; současný backend zůstává funkční bez SHM.

Editor, historie, clipboard, tray, profily, recording a cloud zůstávají mimo rozsah. GUI je jen overlay pro výběr výřezu a okna.
