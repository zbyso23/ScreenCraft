# ScreenCraft — implementační specifikace (0.1 + rozšíření 0.2, 0.3, 0.4.0)

Původní rozsah SC.00–SC.12; od 0.4.0 navíc opt-in rezident (SC.17). Ubuntu 24.04 x86_64, Rust stable, nula Cargo dependencies. X11 je jediný funkční capture backend v 0.1. Wayland omezení je výslovně povolený výsledek průzkumu v SC.02.

| ID | Realizace | Ověření |
|---|---|---|
| SC.00 | One-shot CLI; capture, save, optional sound, exit | `tests/integration.py` |
| SC.01 | Stable 1.100.1, Rust + FFI k runtime SONAME, žádná síťová logika, lokální X socket, implicitně one-shot; volitelný daemon od 0.4.0 | Cargo offline, ldd, test procesu |
| SC.02 | XRandR 1.5 `XRRGetMonitors`, primární flag nebo jediný aktivní monitor; XGetImage ZPixmap; TrueColor conversion; XFixes premultiplied ARGB | Rust testy a Xvfb s posunutým primárním monitorem, RGB565, clipping |
| SC.03 | PNG RGB8, Sub filter, streaming zlib level 1, IDAT bloky 64KiB, CRC32 | Nezávislé dekódování, CRC a barvy v Python stdlib |
| SC.04 | Lokální čas přes localtime_r; Screenshot_[NNN_]YYYYMMDDHHMMSS.png; create_new temp v cíli, mode 0600, flush/fsync, renameat2 RENAME_NOREPLACE; fallback hardlink pouze při nepodporované operaci | Rust storage tests, paralelní procesy, permission denied |
| SC.05 | OsString CLI, explicitní chybová hlášení, stdout cesta, 0 při uloženém PNG | Parser + CLI integrace |
| SC.06 | XDG + HOME fallback, jednoduchý ini, default bez zápisu configu | Parser, XDG a precedence |
| SC.07 | 120ms FM syntéza, ALSA dynamicky načtená pouze při potřebě, 450ms celkový timeout, zvuk až po uložení | Unit syntéza, reálné ALSA PCM file/null, audio error a silent |
| SC.08 | Build/install/uninstall skripty, install do ~/.local/bin, vlastní zkratky od 0.4.0 | Isolated HOME test |
| SC.09 | Spustitelné Rust a Xvfb testy, explicitní fyzické testy NOT RUN | REPORT.md |
| SC.10 | Čtyři rozlišení, pět opakování, peak RSS, časové fáze | tests/benchmark.py, BENCHMARK_RAW.json |
| SC.11 | Zdrojový strom, dokumentace, testy a ELF binárka | ZIP obsah |
| SC.12 | Žádná screenshot history, editor, clipboard, tray, recording ani cloud. (0.2: region select a window select povoleny, viz SC.13–SC.15) | Inspekce zdrojů a CLI |
| SC.13 | Výřez: `crop=X,Y,W,H` v root souřadnicích, `--crop`, `--full`, `--clear-crop`; ořez na aktuální obrazovku; atomický zápis konfigurace zachovávající ostatní řádky | Rust testy config/cli/rect, `tests/interactive_test.py` |
| SC.14 | Overlay (`--set-crop`, `--window`): override-redirect okno přes celou obrazovku, zmrazený snímek v server-side pixmapách (světlý + ztmavený), grab myši a klávesnice, výběr jako čistý stavový automat (`select.rs`); okno z `_NET_CLIENT_LIST_STACKING` (fallback XQueryTree), vnější rámeček `_NET_FRAME_EXTENTS` minus `_GTK_FRAME_EXTENTS`; snímek okna ze zmrazeného obrazu | Rust testy select/windows, XTest v Xvfb |
| SC.16 | Wayland: Screenshot portál (neinteraktivní, `handle_token`, match na Response před voláním, timeout 120 s), host Registry `io.github.zbyso23.ScreenCraft` (best effort), Mutter `GetCurrentState` → logické monitory (layout-mode, scale, transform), měřítko odvozené z rozměru snímku, PNG dekodér, smazání souboru portálu; bez Mutteru primární monitor fail closed | Rust testy (layout, URI, PNG), `tests/wayland_test.py` (mock portálu a Mutteru na privátní D-Bus) |
| SC.15 | `screencraft-mcp`: samostatný zdroják `src/bin/screencraft-mcp.rs`, stdio JSON-RPC 2.0, vlastní JSON parser (`json.rs`), 7 nástrojů; stdout pouze protokol; snímek okna s volitelnou aktivací (`_NET_ACTIVE_WINDOW`, bez WM `XMapRaised`) | Rust testy protokolu, end-to-end MCP relace v Xvfb |

## SC.17 — Resident (0.4.0)

- Samostatné akce `--listen`, `--daemon`, `--stop`; default beze změny. X11 pasivní přesné graby, lock-modifier varianty, XKB detectable auto-repeat, spuštění na uvolnění klávesy. Print/Sys_Req a jejich keycode varianty jsou rezervovány. Nepřepisovat systémovou konfiguraci. Všechny nebo žádné graby.
- `poll(-1)` na X11, self-pipe a lokálním řídicím socketu. SIGINT/SIGTERM uvolní graby a ukončí potomka. SIGCHLD probudí reap. Linux abstract Unix socket pro UID + X server, SO_PEERCRED a verzovaný stop/ack protokol; žádné PID soubory ani signály na cizí procesy. Nejde o izolaci mezi programy se stejným UID. Při havárii rezidentu PR_SET_PDEATHSIG ukončí aktivní capture/overlay. Násilné ukončení během ukládání může zanechat skrytý temp dle původního storage kontraktu, ne nekompletní publikovaný PNG.
- Jeden aktivní capture child, bez fronty, při zaneprázdnění ignoruj další zkratky. Vlastní capture backendy se nemění. Znovunačtení běžné konfigurace při akci; klávesové mapování načtené při startu, změna vyžaduje restart. Žádné rezidentní obrazové buffery.
- `[shortcuts]` sekce se zachovává při aktualizaci `crop`/`directory`. Validace shortcut výrazů při startu rezidentu. Žádná nová Cargo dependency. Wayland resident nepodporován, bez předstírání Xwayland podpory.
- `--daemon`: potvrzení až po úspěšných grabech, stdio odpojené, start timeout 5 s; `--stop` čeká na potvrzení uvolnění. `--listen` je doporučený foreground pro logy a volitelnou systemd user service. Instalace jednotky pouze explicitním `--service`, enable samostatně uživatelem.
- Ověření: `tests/shortcuts_test.py` (původní RED beze změny), `tests/resident_extra.py`, `tests/service_test.py`, `tests/resident_benchmark.py`, stávající regresní sady. Viz REPORT.md.

## Pipeline a vlastnictví prostředků

`CLI/MCP/config → session check → local X display → area (region | saved crop | primary monitor | window) → XImage → row converter (+ optional cursor) → PNG zlib stream → temp file → sync → atomic publish → sound → exit`

- XImage, XRandR monitor list, cursor image a X display mají RAII uvolnění. Xlib capture serializován v rámci procesu; primární geometrie není měnitelná zvenčí. Nevyžaduje X server pro --help/--version nebo Rust unit testy.
- Žádné FFI volání po jednotlivém pixelu. 32bit little-endian BGRX fast path; 8/16/24/32bpp TrueColor s platnými souvislými maskami, endian a stride. Unsupported visual/layout fail closed.
- Cursor z XFixes používá premultiplied ARGB; skládání po řádcích s globálními souřadnicemi a hotspotem. Obraz a kurzor jsou odebrány postupně, nikoli v jediné atomické operaci X serveru; při pohybu může vzniknout malý časový rozdíl.
- PNG encoding drží scanline, 64KiB výstupní buffer, zlib stav, I/O buffer; XGetImage a Xlib mohou dočasně potřebovat další kopii celého obrazu. Kompresní level 1 je návrhová volba pro nízkou latenci.
- Před zveřejněním je PNG kompletní a fsync uspěl. Atomická no-clobber publikace na filesystému podporujícím renameat2 nebo hardlink. Directory fsync po publikaci: při selhání varování, PNG již existuje; nelze zaručit přežití náhlé ztráty napájení. Dočasný soubor je uklizen při obsloužených chybách; SIGKILL/power loss může zanechat skrytý temp soubor. Žádné nebezpečné automatické mazání cizích tempů.
- Audio má vlastní worker pouze uvnitř procesu a bounded čekání; při problému proces skončí bez daemonu, již uložený PNG zůstává. ALSA používá systémový default PCM, jeho nastavení je důvěryhodná konfigurace OS. ScreenCraft nemá HTTP/TCP síťovou logiku; X display je omezen na Unix socket. Externě nakonfigurované směrování zvuku spravuje systém, nikoliv aplikace.

## Wayland

Od 0.3 přes xdg-desktop-portal Screenshot (uživatel povolí jednou, uloženo v permission store portálu) a GNOME Mutter DisplayConfig pro primární monitor a škálování. Žádná privátní API, žádné obcházení oprávnění: povolení uděluje uživatel v dialogu GNOME a lze ho odebrat v Nastavení. Overlay a seznam oken na Waylandu zatím nejsou (viz ROADMAP).

- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.impl.portal.Screenshot.html
- https://discourse.gnome.org/t/take-screenshot-in-gnome-environment-via-its-dbus-api/21144
- https://ubuntu.com/project/docs/maintainers/test-plans/desktop-team/XdgDesktopPortalGnome/
