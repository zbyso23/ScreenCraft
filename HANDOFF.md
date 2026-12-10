# Předávka: na čem pokračovat

## Aktualizace 0.4.0 (lokální release, nepushováno)

Přidán `src/resident.rs`, CLI rezidentní akce, INI `[shortcuts]`, volitelná uživatelská service. Původní capture backendy a MCP implementace nedotčeny. Původní RED testy beze změny, doplněny lifecycle a service testy. Viz REPORT.md, README.md, SPEC.md (SC.17). Wayland vlastní globální zkratky záměrně nedodány, fyzická relace a service smoke test zbývá. Následující text je historická předávka 0.3.2.

Stav k 2026-12-10, větev `master`, verze 0.3.2. Vedlejší větve `claude/crop-window-mcp` a `claude/wayland-portal` jsou celé zamergované (PR #1–#3).

## Hotovo

- **0.2 (PR #1):** výřez (`crop=`, `--crop`, `--full`, `--set-crop`, `--clear-crop`), `--window` a `--set-dir` na X11, MCP server `screencraft-mcp` (7 nástrojů).
- **0.3, Wayland fáze 1 (PR #2):** D-Bus klient nad libdbus (`src/dbus.rs`), Screenshot portál, host Registry (app id `io.github.zbyso23.ScreenCraft`), rozložení monitorů z Mutter DisplayConfig, dekodér PNG (`png::decode`), ořez na primární monitor nebo výřez (`src/capture/wayland.rs`). CLI a MCP `take_screenshot`/`get_screen_info` na Waylandu. `install.sh` přidává `.desktop` soubor. Testy proti mocku portálu a Mutteru (`tests/portal_mock.py`, `tests/wayland_test.py`).
- **0.3.1 (PR #3 + oprava v masteru):** `--window` na Waylandu = interaktivní portál (`interactive: true`), okno nebo oblast vybere nativní UI kompozitoru, obrázek se uloží beze změny, uložený výřez se nepoužije. Zrušení = „screenshot cancelled“, kód 1. Soubor portálu se maže jen z dočasných složek (`take_file()`).
  - Padající test z PR #3 nebyl chybou mocku: v `main.rs` chyběla větev, která volá `wayland::capture_interactive()`, takže `--window` udělal běžný snímek s uloženým výřezem (96×100). Opraveno.
  - `tests/wayland_test.py` po selhání zabije svůj dbus-daemon (dřív zůstal viset a s ním celý `run.sh`).
  - README, help v `src/cli.rs`, REPORT, ROADMAP, `bin/` a `SHA256SUMS` aktualizované. `./tests/run.sh` celý PASS.

- **0.3.2:** `--set-crop` na Waylandu. `wayland::desktop()` vrátí celou plochu z portálu (neinteraktivně) a k ní layout z Mutteru. Overlay (`ui::crop_frozen`) ji vykreslí ztlumenou do pixmapy v Xwaylandu (`x11::Shot::paint`, průměr plochy při zmenšení). Okno je spravované, ne override-redirect, protože to by v Xwaylandu nedostalo fokus klávesnice. Nastavuje `_NET_WM_STATE_FULLSCREEN`+`ABOVE` a `_NET_WM_FULLSCREEN_MONITORS` přes všechny monitory, skutečnou polohu okna sleduje přes ConfigureNotify. Grab myši a klávesnice je jen bonus. `ui::View` převádí mezi layoutem a rootem Xwaylandu: měřítko 1 (logické pixely) i 2 (nativní škálování), jiný poměr stran = chyba. Bez `DISPLAY` vypíše „needs Xwayland“.
  - Testy: `wayland_test.py` (Xvfb 2304×768 i 4608×1536 jako Xwayland, ověření ztlumeného obrazu z portálu, tažení, Enter, předvybraný výřez, Esc), unit test `view_maps_layout_and_xwayland_root`. `Desk` (XTest) se přesunul do `tests/x11_fixture.py`.

## Další kroky

1. Smoke test na skutečném GNOME (Ubuntu 24.04 Wayland a 26.04):
   - dialog s povolením při prvním spuštění z terminálu a pak z klávesové zkratky (největší riziko: GNOME může dialog zablokovat, když aplikace nemá okno),
   - kam portál ukládá soubor (temp vs. `~/Pictures`) a jestli tam po snímku nezůstávají duplikáty,
   - rozměry PNG při zlomkovém škálování (125 %, 150 %) a s monitory o různém DPI,
   - interaktivní `--window` (UI GNOME, zrušení),
   - `--set-crop`: jestli Mutter okno opravdu roztáhne přes všechny monitory (indexy `_NET_WM_FULLSCREEN_MONITORS` z RandR Xwaylandu), jestli dostane fokus klávesnice při spuštění z klávesové zkratky, jestli root Xwaylandu odpovídá layoutu (s `xwayland-native-scaling` i bez něj) a jestli dialog s povolením portálu nepřekryje overlay.
2. MCP okna bez GNOME Shell extension: posoudit izolovanou relaci (headless kompozitor / Xvfb) pro automatizaci vs. interaktivní portál; extension až jako poslední možnost.

## Jak testovat

`./tests/run.sh` (fmt, clippy, unit testy, X11 integrace, overlay přes XTest, Wayland mock, instalace). Potřeba: Rust stable, Xvfb, dbus-daemon, libXtst, Python 3 (jen stdlib).
