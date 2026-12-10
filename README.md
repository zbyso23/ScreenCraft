# ScreenCraft 0.4.0 — native Linux screenshot utility

**Screenshot → PNG → FM cinknutí → exit.** Volitelné vlastní globální zkratky v lehkém rezidentním režimu na X11. Žádný účet, telemetrie, síťové API, asset ani externí Cargo crate. Okno na obrazovce se ukáže jen při interaktivním výběru výřezu (`--set-crop`) nebo okna (`--window`).

Dvě binárky nad jednou knihovnou:

- `screencraft` — jednorázové CLI a volitelný rezident s vlastními zkratkami (snímek, výběr výřezu, výběr okna).
- `screencraft-mcp` — MCP server (stdio) pro AI agenty: snímek obrazovky/výřezu, seznam oken a snímek zvoleného okna.

## Stav a důležitá omezení

- Funkční X11 backend (Xorg, XRandR ≥ 1.5, TrueColor). Testováno skutečným Xvfb; skutečné Ubuntu 24.04, fyzické monitory a reproduktory musí projít smoke testem na cílovém počítači.
- Wayland (0.3): snímek přes xdg-desktop-portal (Screenshot) a geometrii monitorů z GNOME Mutter. Funguje primární monitor, uložený výřez, `--crop`/`--full` a MCP `take_screenshot`/`get_screen_info`. `--window` jde přes nativní výběr kompozitoru, `--set-crop` přes Xwayland nad zmrazeným snímkem z portálu. Zatím **ne**: kurzor a MCP nástroje pro okna, viz [Wayland](#3c-wayland). XWayland se nikdy nepoužívá jako falešný zdroj obrazu. Ověřeno proti mocku portálu, na skutečném GNOME zatím ne.
- Binárky `bin/screencraft` a `bin/screencraft-mcp` jsou Linux x86_64 ELF (0.4.0 sestaveno Rust 1.100.1 stable, stripped, LTO). Nejvyšší přímo požadovaný symbol GLIBC_2.39, odpovídající glibc Ubuntu 24.04; skutečný běh na Ubuntu v tomto prostředí neověřen.
- Pro standardní X11 desktop zachytí skutečné pixely framebufferu v obdélníku primárního monitoru. Hardwarové transformace, zrcadlení, fractional scaling a výstupy s nestandardním mapováním fyzických pixelů vyžadují zvláštní ověření. V konfiguraci s více monitory bez jednoznačně deklarovaného primárního monitoru skončí s chybou, neukládá celý desktop.

## 1. Instalace bez root

Naklonuj repozitář (nebo rozbal ZIP) a přejdi do jeho adresáře:

```sh
./install.sh
~/.local/bin/screencraft --version
~/.local/bin/screencraft-mcp --version
~/.local/bin/screencraft --cursor --dir "$HOME/Pictures/Screenshots"
```

Instalátor nainstaluje obě binárky do `~/.local/bin`: přednostně z lokálního release buildu, jinak přibalené; pokud ani jedna neexistuje, pokusí se o build. Nemění zkratky. Pokud archivátor nezachoval spustitelné bity, použij `sh install.sh` nebo `chmod +x *.sh`.

Potřebné runtime knihovny (obě binárky): `libX11.so.6`, `libXrandr.so.2`, `libXfixes.so.3`, `libdbus-1.so.3`, `libz.so.1`, glibc, libgcc_s, libm a jejich systémové závislosti. Volitelně `libasound.so.2` pro zvuk. Na Ubuntu balíčky typicky `libx11-6 libxrandr2 libxfixes3 libdbus-1-3 zlib1g libasound2t64` (na desktopu Ubuntu bývají všechny předinstalované, i na čistém Waylandu). Pokud chybí, instaluj pomocí správce balíčků dle své konfigurace. Instalátor sám nic nestahuje.

## 2. Vlastní globální zkratky (X11)

```sh
screencraft --listen    # popředí, Ctrl+C ukončí
screencraft --daemon    # pozadí, úspěch až po registraci všech zkratek
screencraft --stop      # zastaví rezident na stejném DISPLAY
```

Výchozí zkratky:

| Zkratka | Akce |
|---|---|
| Ctrl+Shift+F9 | Uložený výřez, jinak primární monitor |
| Ctrl+Shift+F10 | Celý primární monitor |
| Ctrl+Shift+F11 | Nastavit uložený výřez |
| Ctrl+Shift+F12 | Vybrat okno a vyfotit |

ScreenCraft čeká na události X11. Akce se spustí při uvolnění klávesy; držení neopakuje snímek. Při probíhající akci se další zkratky ignorují. Každá akce používá existující jednorázové CLI, znovu načte konfiguraci a po dokončení skončí. Rezident nezachytává obraz při startu a nedrží obrazové buffery. Kolize kterékoli zkratky znamená neúspěšný start, všechny již získané graby se uvolní. Systémový Print Screen (včetně kombinací) je rezervován a nemění se. Po změně hotkey konfigurace nebo mapování klávesnice rezident restartuj. `--listen`, `--daemon`, `--stop` jsou samostatné akce; nastavení snímání se bere z INI. Jeden rezident na uživatele a X server. `--daemon` odpojuje standardní I/O; pro diagnostiku použij `--listen` nebo službu a její journal.

**Wayland:** vlastní globální zkratky nejsou v 0.4.0 implementovány. `--listen`/`--daemon` skončí s vysvětlením, bez Xwayland fallbacku. Jednorázové snímání a MCP fungují dle původních schopností portálu. Žádné změny konfigurace GNOME/KDE, evdev, root ani obcházení compositoru.

### Volitelná uživatelská služba

```sh
./install.sh --service
systemctl --user daemon-reload
systemctl --user enable --now screencraft.service
# ukončení a vypnutí automatického startu:
systemctl --user disable --now screencraft.service
```

Instalátor pouze uloží jednotku; bez druhého příkazu se služba nezapne. Pouze pro X11 session s funkčním systemd user managerem, aktivním `graphical-session.target` a správně importovaným `DISPLAY`/`XAUTHORITY`. V případě kolize služba skončí, bez restartovací smyčky. Pokud desktop správu grafické relace přes systemd nepodporuje, použij `--listen` nebo `--daemon`. Služba je testována instalací s mock systemctl, nikoli na skutečném desktopovém přihlášení.

## 3. Konfigurace

`$XDG_CONFIG_HOME/screencraft/config.ini`, jinak `~/.config/screencraft/config.ini`. Soubor se nemusí vytvořit.

```ini
directory=~/Pictures/Screenshots
cursor=false
sound=true
crop=410,250,1280,720

[shortcuts]
capture=Ctrl+Shift+F9
full=Ctrl+Shift+F10
crop=Ctrl+Shift+F11
window=Ctrl+Shift+F12
```

`crop=X,Y,ŠÍŘKA,VÝŠKA` je uložený výřez v souřadnicích X obrazovky (všechny monitory, počátek vlevo nahoře). Když chybí, snímá se celý primární monitor. Klíče `directory` a `crop` umí zapsat i samo CLI (`--set-dir`, `--set-crop`, `--clear-crop`) a MCP server. Ostatní řádky a komentáře se při zápisu zachovají.

Klíče capture konfigurace patří před `[shortcuts]`; sekce je volitelná a neuvedené zkratky mají default. Názvy kláves jsou X11 keysym (např. F8, a), modifikátory Ctrl/Control, Shift, Alt, Super/Meta, s povinným Ctrl/Alt/Super. Neplatné a duplicitní vazby se odmítnou při startu rezidentu.

Prázdné řádky a komentáře `#`/`;` jsou povolené. Boolean `true`/`false`; neznámé nebo neplatné položky jsou chybou. CLI má přednost. `~/` expanduje HOME i bez shellu. Relativní cílová cesta se vztahuje k pracovnímu adresáři procesu. Výstupní PNG má oprávnění 0600, adresáře vzniknou podle umask.

```sh
screencraft
screencraft --cursor
screencraft --no-cursor
screencraft --dir ~/Screenshots
screencraft --cursor --dir ~/Screenshots
screencraft --silent
screencraft --crop 100,100,800,600   # jednorázový výřez
screencraft --full                   # ignoruj uložený výřez, celý primární monitor
screencraft --set-crop               # vyber výřez myší a ulož ho
screencraft --clear-crop
screencraft --window                 # vyber okno myší a vyfoť ho
screencraft --set-dir ~/Obrázky/Snímky   # ulož výchozí složku (vytvoří se)
screencraft --help
screencraft --version
```

Cílová složka (`--dir`, `--set-dir`, `directory=`) se vytvoří, pokud neexistuje, včetně nadřazených složek.

### Výběr výřezu (`--set-crop`)

Obrazovka zamrzne a ztmaví se, vybraná oblast je v plném jasu s úchyty a popiskem `ŠÍŘKA x VÝŠKA at X,Y`. Pokud už je výřez uložený, je předvybraný.

| Akce | Ovládání |
|---|---|
| nový výřez | táhnout myší mimo výřez |
| posun | táhnout uvnitř výřezu |
| změna velikosti | táhnout za hranu nebo roh (kurzor se změní) |
| jemný posun | šipky (Shift = 10 px) |
| šířka/výška | Ctrl + šipky (Shift = 10 px) |
| potvrdit | Enter, mezerník nebo dvojklik do výřezu |
| zrušit | Esc, `q` nebo pravé tlačítko (konfigurace se nezmění, návratový kód 1) |

Po potvrzení se výřez uloží jako `crop=` a každý další `screencraft` nebo Ctrl+Shift+F9 fotí jen tuto oblast. Výřez může přesahovat přes více monitorů. Pokud se změní rozlišení, ořízne se na aktuální obrazovku.

### Snímek okna (`--window`)

Obrazovka zamrzne, okno pod kurzorem se zvýrazní (název a rozměry). Kliknutí nebo Enter ho vyfotí, Esc nebo pravé tlačítko zruší. Uloží se přesně to, co bylo vidět v okamžiku spuštění: vnější rámeček okna včetně titulku, bez stínů GTK (CSD). Překrývající okna, která byla nad ním, budou ve snímku také. Pro zakryté okno použij MCP `screenshot_window`, které okno nejdřív aktivuje.

Popisky v overlayi používají X core font (Latin-1), takže znaky mimo Latin-1, například česká diakritika v názvech oken, se zobrazí jako `?`. Do snímku se popisky nedostanou.

## 3b. MCP server (`screencraft-mcp`)

Model Context Protocol přes stdio (JSON-RPC 2.0, jedna zpráva na řádek, protokoly 2025-06-18 / 2025-03-26 / 2024-11-05). Bez sítě: server běží jen po dobu MCP relace jako potomek klienta.

| Nástroj | Co dělá |
|---|---|
| `take_screenshot` | PNG obrazovky. Priorita oblasti: argument `region` → uložený výřez → celý primární monitor. `full_monitor`, `cursor`, `directory`, `sound`, `return_image` |
| `list_windows` | okna aplikací od nejvyššího: `id`, `id_hex`, `title`, `class`, `pid`, geometrie, `visible`, `minimized`, `focused`, `desktop` |
| `screenshot_window` | PNG jednoho okna podle `id` nebo jednoznačného podřetězce `title` (i třídy). Výchozí `activate=true`: okno se nejdřív zvedne a aktivuje, takže ho nic nepřekrývá |
| `get_screen_info` | velikost obrazovky, monitory (primární), uložený výřez, výstupní složka |
| `set_crop` / `clear_crop` | uloží / smaže výřez (stejný `crop=` jako CLI) |
| `set_directory` | uloží výchozí složku (absolutní nebo `~/…`) a vytvoří ji |

Výsledek obsahuje cestu k PNG (text i `structuredContent`). S `return_image=true` přibude PNG jako image content (do 10 MiB). Zvuk se řídí `sound=` v konfiguraci, takže uživatel slyší, když agent fotí. Dá se vypnout argumentem `sound=false`.

Registrace v klientovi, příkaz s absolutní cestou:

```sh
claude mcp add screencraft -- ~/.local/bin/screencraft-mcp     # Claude Code
```

```json
{ "mcpServers": { "screencraft": { "command": "/home/USER/.local/bin/screencraft-mcp" } } }
```

Server potřebuje `DISPLAY` grafické relace X11. Klient spuštěný z desktopu ho dědí. Pro klienty spuštěné jinak přidej `"env": {"DISPLAY": ":0"}`.

Při úspěchu stdout obsahuje cestu uloženého PNG. Chyba jde na stderr a vrací 1. Selhání audia po úspěšném zápisu je varování a návratový kód zůstává 0. Zvuk je originální 120ms dvoutónová FM syntéza v duchu OPL-3 (nikoli emulace čipu). Používá ALSA `default` PCM; na desktopu může být směrován přes PipeWire/PulseAudio. Není zaručen zvuk na každé konfiguraci; `--silent` backend vůbec neotevírá.

## 3c. Wayland

Na Waylandu ScreenCraft nesnímá sám. Požádá **xdg-desktop-portal** o snímek celé plochy (neinteraktivně), z GNOME Mutteru (`org.gnome.Mutter.DisplayConfig`) zjistí rozložení monitorů a škálování, vrácené PNG dekóduje, vyřízne požadovanou oblast v plném rozlišení a soubor portálu smaže.

- **První spuštění:** GNOME se zeptá, jestli smí ScreenCraft pořizovat snímky obrazovky. Po povolení se už neptá. Volbu najdeš v Nastavení → Aplikace → ScreenCraft (díky `.desktop` souboru, který nainstaluje `install.sh`, s app id `io.github.zbyso23.ScreenCraft`). Doporučení: první snímek pořiď z terminálu (`~/.local/bin/screencraft`), ne z klávesové zkratky. Na dialog je 120 s. Zamítnutí znamená návratový kód 1 a nic se neuloží.
- **Souřadnice** výřezu (`crop=`, `--crop`, MCP `region`/`set_crop`) jsou na Waylandu v *layout* souřadnicích GNOME, tedy v logických pixelech po škálování, stejně jako ukazuje Nastavení → Displeje. PNG má přesto plné fyzické rozlišení: výřez 1280×720 na monitoru se škálováním 200 % dá PNG 2560×1440. MCP `get_screen_info` vrací monitory v těchto souřadnicích (`"backend": "wayland-portal"`).
- **Primární monitor** se bere z Mutteru. Na jiných prostředích než GNOME Mutter chybí, takže bez výřezu ScreenCraft skončí s chybou (fail closed). S výřezem funguje a souřadnice jsou pak pixely celého snímku.
- **`--window`** otevře interaktivní portál: okno nebo oblast vybereš v nativním UI desktopu (GNOME, KDE, Sway), vrácený obrázek se uloží tak, jak je, uložený výřez se nepoužije. Zrušení výběru vypíše „screenshot cancelled“ a skončí s kódem 1. Soubor portálu ScreenCraft smaže jen z dočasných složek (`$XDG_RUNTIME_DIR`, cache, `$TMPDIR`); kopii, kterou si desktop nechá např. v `~/Pictures/Screenshots`, nechá být.
- **`--set-crop`** si nejdřív vyžádá snímek celé plochy z portálu a pak ho ztlumený ukáže v okně přes celou obrazovku v Xwaylandu (potřebuje `DISPLAY`). Ovládání je stejné jako na X11 a výřez se uloží v layout souřadnicích. Funguje, ať Xwayland běží v logických, nebo fyzických pixelech. Na skutečném GNOME zatím neověřeno: roztažení okna přes víc monitorů (`_NET_WM_FULLSCREEN_MONITORS`) a fokus klávesnice.
- **Zatím nejde:** kurzor ve snímku (portál ho nedává; `--cursor` vypíše varování) a MCP `list_windows`/`screenshot_window`, protože Wayland aplikacím seznam oken nedá. Plán je v ROADMAP.
- Latence je vyšší než na X11, protože portál ukládá a ScreenCraft dekóduje PNG celé plochy.

## 4. Build a testy

```sh
# Rust stable již na PATH, nebo explicitní cesta k rozbalenému toolchainu:
RUST_TOOLCHAIN_DIR=/path/to/rust-toolchain ./build.sh
# s PATH nastaveným na příslušný toolchain:
./tests/run.sh
python3 tests/interactive_test.py target/release   # overlay přes XTest + MCP relace
python3 tests/wayland_test.py target/release       # Wayland: mock portálu + Mutteru na privátní D-Bus
python3 tests/shortcuts_test.py target/release/screencraft
python3 tests/resident_extra.py target/release/screencraft
python3 tests/resident_benchmark.py target/release/screencraft
python3 tests/benchmark.py target/release/screencraft BENCHMARK_RAW.json
```

Pro build je potřeba systémový linker (např. gcc/binutils) a uvedené dynamické knihovny. Pro testy Python 3 (pouze stdlib), Xvfb, dbus-daemon, libXtst (XTest pro simulaci myši/klávesnice), GNU time a ALSA runtime. Nejde o aplikační Cargo dependencies. Testy vytvářejí izolovaný X server, nikdy nezachycují skutečnou plochu. Xvfb lokální socket, TCP vypnutý. Benchmark je syntetický; viz BENCHMARK.md a REPORT.md.

## 5. Odinstalace

```sh
./uninstall.sh
```

Před odinstalací zastav ručně spuštěný rezident (`screencraft --stop` nebo Ctrl+C). Odstraní obě binárky a `.desktop` soubor. Pokud je přítomna naše volitelná service, bezpečně ji nejdřív vypne; při selhání nebo cizí/modifikované jednotce odinstalaci přeruší. Zůstává konfigurace, screenshoty, systémové zkratky, MCP klient a povolení v portálu.
