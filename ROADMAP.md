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

## 0.3 — Wayland, fáze 1

- [x] D-Bus klient nad libdbus (FFI, bez crates), Screenshot portál, host Registry (app id).
- [x] Rozložení monitorů a škálování z Mutter DisplayConfig; mapování layout → pixely snímku.
- [x] Dekodér PNG (inflate + všechny filtry), ořez na primární monitor / výřez, smazání souboru portálu.
- [x] CLI a MCP `take_screenshot`/`get_screen_info` na Waylandu; testy proti mocku portálu.
- [ ] Ověřit na skutečném GNOME 46 (Ubuntu 24.04 Wayland) a GNOME 50 (Ubuntu 26.04): dialog povolení při spuštění ze zkratky, název/ikona v dialogu, umístění souboru portálu, fractional scaling, rotace.

## Wayland, fáze 2 (původní návrh, část dodána v 0.3.2)

- [x] `--set-crop` na Waylandu: overlay jako fullscreen okno v Xwaylandu nad zmrazeným obrazem z portálu (0.3.2; na skutečném GNOME neověřeno).
- [x] `--window` na Waylandu: interaktivní portál (nativní UI kompozitoru), hotovo v 0.3.1.
- [ ] MCP okna bez GNOME Shell extension, varianty k posouzení:
  - izolovaná relace (headless kompozitor typu cage/weston nebo Xvfb): MCP spustí cílovou aplikaci samostatně a snímá její výstup; vhodné pro automatizaci, ne pro živou plochu uživatele;
  - interaktivní portál z MCP: uživatel okno vybere ručně (není plně automatické).
- [ ] GNOME Shell extension (seznam oken / snímek okna / kurzor) jen jako poslední možnost; údržba napříč verzemi GNOME.

## 0.4.0 — vlastní hotkeys a rezident

- [x] RED před implementací; GREEN původních 16 skupin beze změn testů.
- [x] --listen / --daemon / --stop, X11 passive grabs, konfigurovatelné zkratky, bez konfliktu s Print Screen.
- [x] Lifecycle, crash cleanup, kolize, bezpečná instalace volitelné uživatelské jednotky, ECO benchmark.
- [ ] Fyzický desktop Ubuntu 24.04 X11, skutečný systemd graphical-session target, hotkey latency s reálným hardwarem.
- Wayland globální zkratky nejsou součástí 0.4.0; pouze pokud platforma dovolí, bez hacků a bez změn systémových zkratek.

## Později (bez automatického rozšíření scope)

- XShm capture pouze pokud skutečné N4020 benchmarky prokážou přínos; současný backend zůstává funkční bez SHM.

Editor, historie, clipboard, tray, profily, recording a cloud zůstávají mimo rozsah. GUI je jen overlay pro výběr výřezu a okna.
