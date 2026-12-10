# ScreenCraft 0.1 — implementační specifikace

Rozsah dle zadání SC.00–SC.12; žádný nový aplikační režim. Ubuntu 24.04 x86_64, Rust stable, nula Cargo dependencies. X11 je jediný funkční capture backend v 0.1. Wayland omezení je výslovně povolený výsledek průzkumu v SC.02.

| ID | Realizace | Ověření |
|---|---|---|
| SC.00 | One-shot CLI; capture, save, optional sound, exit | `tests/integration.py` |
| SC.01 | Stable 1.100.1, Rust + FFI k runtime SONAME, žádná síťová logika, lokální X socket, žádný daemon | Cargo offline, ldd, test procesu |
| SC.02 | XRandR 1.5 `XRRGetMonitors`, primární flag nebo jediný aktivní monitor; XGetImage ZPixmap; TrueColor conversion; XFixes premultiplied ARGB | Rust testy a Xvfb s posunutým primárním monitorem, RGB565, clipping |
| SC.03 | PNG RGB8, Sub filter, streaming zlib level 1, IDAT bloky 64KiB, CRC32 | Nezávislé dekódování, CRC a barvy v Python stdlib |
| SC.04 | Lokální čas přes localtime_r; Screenshot_[NNN_]YYYYMMDDHHMMSS.png; create_new temp v cíli, mode 0600, flush/fsync, renameat2 RENAME_NOREPLACE; fallback hardlink pouze při nepodporované operaci | Rust storage tests, paralelní procesy, permission denied |
| SC.05 | OsString CLI, explicitní chybová hlášení, stdout cesta, 0 při uloženém PNG | Parser + CLI integrace |
| SC.06 | XDG + HOME fallback, jednoduchý ini, default bez zápisu configu | Parser, XDG a precedence |
| SC.07 | 120ms FM syntéza, ALSA dynamicky načtená pouze při potřebě, 450ms celkový timeout, zvuk až po uložení | Unit syntéza, reálné ALSA PCM file/null, audio error a silent |
| SC.08 | Build/install/uninstall skripty, install do ~/.local/bin, manuální zkratka | Isolated HOME test |
| SC.09 | Spustitelné Rust a Xvfb testy, explicitní fyzické testy NOT RUN | REPORT.md |
| SC.10 | Čtyři rozlišení, pět opakování, peak RSS, časové fáze | tests/benchmark.py, BENCHMARK_RAW.json |
| SC.11 | Zdrojový strom, dokumentace, testy a ELF binárka | ZIP obsah |
| SC.12 | Žádné GUI, screenshot history, region select, editor, clipboard, tray, recording ani cloud | Inspekce zdrojů a CLI |

## Pipeline a vlastnictví prostředků

`CLI/config → session check → local X display → primary rectangle → XImage → row converter (+ optional cursor) → PNG zlib stream → temp file → sync → atomic publish → sound → exit`

- XImage, XRandR monitor list, cursor image a X display mají RAII uvolnění. Xlib capture serializován v rámci procesu; primární geometrie není měnitelná zvenčí. Nevyžaduje X server pro --help/--version nebo Rust unit testy.
- Žádné FFI volání po jednotlivém pixelu. 32bit little-endian BGRX fast path; 8/16/24/32bpp TrueColor s platnými souvislými maskami, endian a stride. Unsupported visual/layout fail closed.
- Cursor z XFixes používá premultiplied ARGB; skládání po řádcích s globálními souřadnicemi a hotspotem. Obraz a kurzor jsou odebrány postupně, nikoli v jediné atomické operaci X serveru; při pohybu může vzniknout malý časový rozdíl.
- PNG encoding drží scanline, 64KiB výstupní buffer, zlib stav, I/O buffer; XGetImage a Xlib mohou dočasně potřebovat další kopii celého obrazu. Kompresní level 1 je návrhová volba pro nízkou latenci.
- Před zveřejněním je PNG kompletní a fsync uspěl. Atomická no-clobber publikace na filesystému podporujícím renameat2 nebo hardlink. Directory fsync po publikaci: při selhání varování, PNG již existuje; nelze zaručit přežití náhlé ztráty napájení. Dočasný soubor je uklizen při obsloužených chybách; SIGKILL/power loss může zanechat skrytý temp soubor. Žádné nebezpečné automatické mazání cizích tempů.
- Audio má vlastní worker pouze uvnitř procesu a bounded čekání; při problému proces skončí bez daemonu, již uložený PNG zůstává. ALSA používá systémový default PCM, jeho nastavení je důvěryhodná konfigurace OS. ScreenCraft nemá HTTP/TCP síťovou logiku; X display je omezen na Unix socket. Externě nakonfigurované směrování zvuku spravuje systém, nikoliv aplikace.

## Wayland

Záměrně není neúplný backend. GNOME Shell Screenshot D-Bus rozhraní je omezené; Screenshot portal nezaručuje tiché snímání primárního monitoru a může vyžadovat souhlas; ScreenCast/PipeWire pracuje s uživatelem autorizovaným streamem, ne univerzálním tichým one-shot API. Budoucí backend pouze pokud půjde splnit kontrakt. Žádná privátní API obcházející oprávnění.

- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.impl.portal.Screenshot.html
- https://discourse.gnome.org/t/take-screenshot-in-gnome-environment-via-its-dbus-api/21144
- https://ubuntu.com/project/docs/maintainers/test-plans/desktop-team/XdgDesktopPortalGnome/
