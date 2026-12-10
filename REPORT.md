# ScreenCraft — REPORT

## 0.4.0 — GREEN / resident hotkeys

Build: Debian 13 x86_64, dodaný Rust 1.100.1 stable, offline/locked, LTO/strip. `tests/run.sh` dokončen celý s exit 0 (`evidence/GREEN_FULL.log`, `.exitcode`).

| Kontrola | Výsledek |
|---|---|
| fmt + Clippy -D warnings | PASS |
| Cargo debug | PASS: 29 lib + 2 MCP + 4 storage = 35 |
| Cargo release | PASS: 35 |
| X11 integration | PASS: 16 skupin |
| Interaktivní overlay + MCP | PASS: 8 skupin |
| Wayland mock | PASS: 9 skupin |
| Původní RED suite | PASS: 16/16, soubory testů a fixture shodné s RED overlay |
| Dodatečné lifecycle | PASS: 5/5 (shutdown během overlaye, SIGKILL, config, stop unrelated, daemon collision) |
| Install/uninstall | PASS |
| Optional user service | PASS mock systemctl, nikoli živá session |
| Resident benchmark | PASS, 0 CPU ticks / 5 s; RSS 2344 KiB; medián 40.72 ms klávesa → PNG, 10 vzorků |

První GREEN pokus odhalil `NoSymbol` → nenulový X keycode; explicitně opraveno bez změny testu. První kompletní regrese byla ukončena timeoutem po první Wayland skupině; příčina nepotvrzena. Samostatný rerun nové i původní 0.3.2 prošel 9/9 a následující kompletní běh skončil exit 0. Logy obou pokusů zachovány. D-Bus v kontejneru hlásil omezení fd limitu, neblokovalo PASS.

Binárky: screencraft 638960 B, screencraft-mcp 617928 B; maximální GLIBC symbol 2.39 / 2.34. Žádné nové Cargo dependency; X11 využívá již existující libX11. Capture, storage, PNG, Wayland a MCP zdrojáky beze změny. Ze starých testů upraveny pouze dvě verze očekávaných CLI výstupů (integration/install). Zdrojový archiv neobsahuje build cache ani dva náhodné screenshoty v adresáři `b''` z původního archivu.

Rozhodnutí: hotkey akce na release, další akce při busy ignorovány, config snímání znovu načten při každém capture, po změně mapy/zkratek restart. Wayland resident záměrně nepodporován; původní capture portal zachován. Fyzický Ubuntu/GNOME X11, N4020, skutečná uživatelská service/autostart, živý Wayland compositor NOT RUN. `systemd-analyze verify` zde nemohl ověřit ExecStart kvůli neinstalované cestě v reálném HOME; mock test prošel. Při násilném zabití uprostřed zápisu může zůstat skrytý temp (původní storage kontrakt). `--daemon` záměrně odpojuje stderr po startupu, service/foreground pro diagnostiku.

Následující sekce jsou historické výsledky, nikoli nově měřené benchmarky.

## 0.3 (Wayland přes portál)

| Kontrola | Výsledek |
|---|---|
| cargo fmt --check, clippy --all-targets -D warnings | PASS |
| cargo test (debug i release) | PASS: 26 lib (nově PNG dekodér všech filtrů a 16 bit, Mutter layout HiDPI/rotace, URI), 2 MCP, 4 storage |
| tests/integration.py | PASS: 16 skupin (Wayland relace nikdy nesnímá X11) |
| tests/interactive_test.py | PASS: 8 skupin |
| tests/wayland_test.py | PASS: 9 skupin (nově `--window` přes interaktivní portál a `--set-crop` přes Xwayland: Xvfb s rootem v logických i fyzických pixelech, XTest): skutečný libdbus klient proti mocku portálu a Mutteru (ctypes + libdbus) na privátním dbus-daemon |
| tests/install_test.py | PASS (+ .desktop soubor) |

Ověřeno proti mocku: primární monitor smíšeného DPI layoutu (1024×768 @1 + 2560×1440 @2) dá PNG 2560×1440 ve správném místě. Výřez přes oba monitory a ořez mimo plochu fungují v layout souřadnicích. Ověřeno pořadí volání Register → GetCurrentState → Screenshot (interactive=false, modal=false), smazání souboru portálu, zamítnutí a chyba portálu (nic se neuloží), situace bez Mutteru (fail closed, výřez v pixelech snímku), MCP na Waylandu a chybějící portál. `--window`: Screenshot s interactive=true bez dotazu na Mutter, obrázek uložen beze změny i při uloženém výřezu, zrušení = kód 1, soubor portálu mimo dočasné složky zůstane.

NOT RUN: skutečný GNOME/xdg-desktop-portal-gnome. Na tom závisí chování dialogu povolení při spuštění z klávesové zkratky, skutečné rozměry snímku při fractional scalingu a umístění souboru portálu.

---


## 0.2 (výřez, výběr okna, MCP)

Prostředí: Debian x86_64, Xvfb, rustc/cargo 1.97 stable, offline build, nula Cargo dependencies. Binárky max GLIBC_2.34.

| Kontrola | Výsledek |
|---|---|
| cargo fmt --check, clippy --all-targets -D warnings | PASS |
| cargo test (debug i release) | PASS: 21 lib, 2 MCP, 4 storage |
| tests/integration.py | PASS: 16 skupin (beze změny chování 0.1) |
| tests/interactive_test.py | PASS: 8 skupin (XTest myš/klávesnice nad skutečnými X okny, MCP stdio relace) |
| tests/install_test.py | PASS: obě binárky, izolovaný HOME |
| Latence běžného snímku 1920×1080 (medián 9 běhů) | 0.1: 33.9 ms, 0.2: 25.9 ms (bez regrese, v rámci šumu) |

Ověřeno v Xvfb: nový výřez tažením, posun, změna velikosti rohem, šipky / Shift / Ctrl, Enter i dvojklik potvrdí, Esc i pravé tlačítko zruší beze změny konfigurace, overlay po sobě nenechá okno; uložený výřez použit implicitně, `--full`, jednorázový `--crop` s ořezem; `--window` zachytí nejvyšší okno pod kurzorem; `--set-dir` vytvoří složku. MCP: initialize/tools/list, seznam oken v pořadí stacking, snímek zakrytého okna po aktivaci, `return_image` (base64 PNG), chybové stavy, odmítnutí Waylandu.

NOT RUN (0.2): skutečný GNOME Xorg (mutter jako WM a compositor, CSD okna, `_NET_ACTIVE_WINDOW`, HiDPI). Testy v Xvfb běží bez window manageru, takže se ověřila větev XQueryTree/XMapRaised a EWMH větev zůstává neověřená.

---

# 0.1

## Výsledek

X11 implementace funkční a sestavená. Wayland není implementován; session je odmítnuta korektně. Finální release binárka je přiložena. Nejde o certifikaci fyzického Ubuntu desktopu.

## Toolchain a prostředí

- Skutečně použit přiložený toolchain: `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)`.
- Samostatný Rust smoke program byl kompilován a spuštěn; výstup `toolchain OK`.
- Linux Debian 13 x86_64, AMD EPYC 9V74, Xvfb dostupné. Žádné stažení crates.
- Cargo.lock obsahuje pouze ScreenCraft. Rust stable, release strip/LTO. ELF 440120 B, max GLIBC_2.34 dle readelf.

## Skutečné výsledky finální verze

| Kontrola | Výsledek |
|---|---|
| cargo fmt --all -- --check | PASS |
| cargo clippy --all-targets --locked --offline -- -D warnings | PASS |
| cargo test --locked --offline | PASS — 12 unit + 4 storage |
| cargo test --release --locked --offline | PASS — 12 unit + 4 storage |
| ./build.sh | PASS |
| tests/integration.py | PASS — 16 skupin, skutečné Xvfb, reálné FFI |
| tests/install_test.py | PASS — izolovaný HOME |
| tests/benchmark.py | PASS — 20 běhů (4 rozlišení) |

Rust test suite se počítá jednou (16 distinct testů), debug a release jsou dvě konfigurace. Integration group může obsahovat více assertions.

## Integrace — finální výstup

```text
PASS CLI help/version and invalid arguments
PASS single-monitor PNG dimensions, CRC, DEFLATE, colors, nested directory
RandR virtual monitor fixture: [(1, 800, 100, 800, 600), (0, 0, 0, 800, 600), (0, 0, 0, 1600, 800)]
PASS real RandR API: primary monitor at nonzero X/Y, excludes other monitor
PASS real XFixes cursor, exact hotspot and clipping against primary monitor
PASS cursor entirely on another monitor excluded
PASS XDG config, tilde expansion, CLI precedence
PASS timestamp uses process local timezone
PASS parallel captures, no overwrite and no temporary files
PASS invalid and unwritable destination
PASS actual permission denial (non-root)
PASS Wayland fail-closed even with valid DISPLAY
PASS remote display rejected and missing X server error
PASS procedural FM audio through ALSA PCM; --silent/config disable; no audio on failed save
PASS audio failure preserves screenshot and exit code 0
PASS one-shot process exits; no lingering ScreenCraft process
PASS real X11 RGB565 (16-bit) conversion
Integration: 16 groups PASS
```

Testovací vícemonitorová konfigurace je vytvořena reálným XRandR API nad virtuálním framebufferem Xvfb; zůstává v ní i automatický monitor Xvfb. Ověřen primární monitor s offsetem (800,100), velikostí 800×600, jinou barvou mimo monitor a přesným ořezem červeného kurzoru 8×8 s hotspotem (3,3). Nejde o test dvou fyzických monitorů nebo GPU ovladače.

ALSA test přehrávání do lokálního file/null PCM nezávisle ověřuje hodnoty skutečně předaných vzorků. Neprokazuje akustický výsledek na reproduktoru. Ověřeno: `--silent`, `sound=false`, žádný zvuk po chybě zápisu, zachování uloženého PNG při chybě audia. Installer test pouze do izolovaného HOME, žádné zkratky změněny.

## Nedokončené / neprovedené testy

| Oblast | Stav / důvod |
|---|---|
| Fyzický Ubuntu 24.04 desktop a GNOME Print Screen | NOT RUN — není k dispozici |
| Skutečné dva monitory, rotace, fractional scaling, neobvyklé mapování pixelů | NOT RUN — pouze virtuální test |
| N4020 | NOT RUN — jiný CPU |
| Fyzické audio / PipeWire-PulseAudio desktop routing | NOT RUN — ALSA file/null ověřeno |
| Wayland screenshot | NOT IMPLEMENTED — omezení portal/GNOME; ověřena detekce a odmítnutí |
| Reálný power-loss nebo SIGKILL během zápisu | NOT RUN — obsloužené chybové cleanup testy ano, skryté temp soubory mohou po násilném pádu zůstat |
| Nestandardní X11 visuals (PseudoColor/DirectColor) | NOT SUPPORTED — explicitní chyba |

## Rozhodnutí a korekce

- Zvuk: originální 120ms dvoutónová dvouoperátorová FM syntéza v duchu OPL-3, ne skutečný OPL-3 emulátor.
- PNG: zlib level 1 a Sub filter pro nízkou latenci, bez externí Cargo knihovny.
- Když není určen primární monitor a existuje více aktivních, bezpečně odmítáme nejednoznačné zachycení.
- Runtime SONAME pro X11, XRandR, XFixes a zlib; ALSA runtime dynamicky (volitelně), nikoli povinný link-time audio backend. Pouze lokální X11 display; systémová audio konfigurace je důvěryhodná hranice.
- V průběhu implementace opraven překlep v počtu formátovacích argumentů benchmark loggeru; finální build, fmt, Clippy, debug/release a integration byly znovu provedeny úspěšně. Výsledky starší binárky nejsou použity v reportu.
- Benchmarks viz BENCHMARK.md; surová data viz BENCHMARK_RAW.json.

## Cílový smoke test po instalaci

1. Xorg relace: `~/.local/bin/screencraft --silent --dir "$HOME/Pictures/Screenshots"`.
2. Zkontrolovat rozměry a barvy PNG, primární monitor.
3. Opakovat s `--cursor` a kurzorem na okraji monitoru.
4. Spustit bez `--silent`, ověřit cinknutí.
5. Přiřadit Print Screen dle README; zkontrolovat, že nezůstane proces.
