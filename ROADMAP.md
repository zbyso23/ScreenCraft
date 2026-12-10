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

## Později (bez automatického rozšíření scope)

- Wayland pouze pokud existuje podporovaný a autorizovaný postup splňující primary-monitor a no-dialog požadavky. Zvážit portal/PipeWire s explicitní konfigurací, nikoli obcházení oprávnění.
- XShm capture pouze pokud skutečné N4020 benchmarky prokážou přínos; současný backend zůstává funkční bez SHM.

GUI, výběr oblasti, editor, historie, clipboard, tray, profily, recording a cloud zůstávají mimo rozsah.
