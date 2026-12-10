# Předávka: na čem pokračovat

Stav k 2026-12-10, větev `claude/wayland-portal` (PR #2), verze 0.3.0.

## Hotovo

- **0.2 (merged, PR #1):** výřez (`crop=`, `--crop`, `--full`, `--set-crop`, `--clear-crop`), `--window` a `--set-dir` na X11, MCP server `screencraft-mcp` (7 nástrojů).
- **0.3, Wayland fáze 1 (PR #2):** D-Bus klient nad libdbus (`src/dbus.rs`), Screenshot portál, host Registry (app id `io.github.zbyso23.ScreenCraft`), rozložení monitorů z Mutter DisplayConfig, dekodér PNG (`png::decode`), ořez na primární monitor nebo výřez (`src/capture/wayland.rs`). CLI a MCP `take_screenshot`/`get_screen_info` na Waylandu. `install.sh` přidává `.desktop` soubor. Testy proti mocku portálu a Mutteru (`tests/portal_mock.py`, `tests/wayland_test.py`).

## Rozpracováno (poslední commit, WIP)

`--window` na Waylandu = interaktivní portál (`interactive: true`): okno nebo oblast vybere nativní UI kompozitoru (GNOME, KDE, Sway) a vrácený obrázek se uloží tak, jak je.

- Kód je hotový: `wayland::capture_interactive()`, větev v `main.rs`, hláška „screenshot cancelled“ při zrušení.
- Soubor portálu se nově maže **jen** z dočasných umístění (`$XDG_RUNTIME_DIR`, cache, `$TMPDIR`), viz `take_file()`. Soubor jinde, např. v `~/Pictures/Screenshots`, kde si ho GNOME může ponechat, zůstane.
- **Neprochází** nová skupina v `tests/wayland_test.py` („--window on Wayland“): vrácené PNG nemá očekávaných 300×200. Assert teď vypisuje skutečný rozměr a barvu. Pravděpodobně jde o mock (`png_rgba('window', …)` v `tests/portal_mock.py`), ne o produkční kód. První krok: pustit `python3 tests/wayland_test.py target/release` a podívat se na výpis.
- Po opravě testu doplnit README (`--window` už na Waylandu funguje přes UI kompozitoru), help text v `src/cli.rs`, REPORT a ROADMAP, a pak přebuildit `bin/` a `SHA256SUMS`.

## Další kroky

1. Opravit test výše a dokončit `--window` na Waylandu (README/help/REPORT).
2. Smoke test na skutečném GNOME (Ubuntu 24.04 Wayland a 26.04):
   - dialog s povolením při prvním spuštění z terminálu a pak z klávesové zkratky (největší riziko: GNOME může dialog zablokovat, když aplikace nemá okno),
   - kam portál ukládá soubor (temp vs. `~/Pictures`) a jestli tam po snímku nezůstávají duplikáty,
   - rozměry PNG při zlomkovém škálování (125 %, 150 %) a s monitory o různém DPI,
   - interaktivní `--window` (UI GNOME, zrušení).
3. Wayland fáze 2 (ROADMAP 0.4): `--set-crop` přes Xwayland overlay se zmrazeným obrazem z portálu; případně GNOME Shell extension pro seznam oken, snímek okna a kurzor v MCP.

## Jak testovat

`./tests/run.sh` (fmt, clippy, unit testy, X11 integrace, overlay přes XTest, Wayland mock, instalace). Potřeba: Rust stable, Xvfb, dbus-daemon, libXtst, Python 3 (jen stdlib).
