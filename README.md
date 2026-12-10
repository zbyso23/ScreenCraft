# ScreenCraft 0.1 — native Linux Print Screen

**Print Screen → PNG → FM cinknutí → exit.** Žádné GUI, daemon, účet, telemetrie, síťové API, asset ani externí Cargo crate.

## Stav a důležitá omezení

- Funkční X11 backend (Xorg, XRandR ≥ 1.5, TrueColor). Testováno skutečným Xvfb; skutečné Ubuntu 24.04, fyzické monitory a reproduktory musí projít smoke testem na cílovém počítači.
- Wayland v 0.1 **není implementován**. I při existenci DISPLAY je Wayland rozpoznán a příkaz skončí s chybou. Nepoužíváme XWayland jako falešný fallback.
- Binárka v `bin/screencraft` je Linux x86_64 ELF, kompilovaná nahraným Rust 1.100.1 stable. Nejvyšší přímo požadovaný symbol GLIBC_2.34, Ubuntu 24.04 používá novější glibc; skutečný běh na Ubuntu v tomto prostředí neověřen.
- Pro standardní X11 desktop zachytí skutečné pixely framebufferu v obdélníku primárního monitoru. Hardwarové transformace, zrcadlení, fractional scaling a výstupy s nestandardním mapováním fyzických pixelů vyžadují zvláštní ověření. V konfiguraci s více monitory bez jednoznačně deklarovaného primárního monitoru skončí s chybou, neukládá celý desktop.

## 1. Instalace bez root

Rozbal ZIP a přejdi do adresáře `ScreenCraft`:

```sh
./install.sh
~/.local/bin/screencraft --version
~/.local/bin/screencraft --cursor --dir "$HOME/Pictures/Screenshots"
```

Instalátor použije lokální release build, jinak přibalenou binárku; pokud ani jedna neexistuje, pokusí se o build. Nemění zkratky. Pokud archivátor nezachoval spustitelné bity, použij `sh install.sh` nebo `chmod +x *.sh`.

Potřebné runtime knihovny: `libX11.so.6`, `libXrandr.so.2`, `libXfixes.so.3`, `libz.so.1`, glibc, libgcc_s, libm a jejich systémové závislosti. Volitelně `libasound.so.2` pro zvuk. Na Ubuntu balíčky typicky `libx11-6 libxrandr2 libxfixes3 zlib1g libasound2t64`. Pokud chybí, instaluj pomocí správce balíčků dle své konfigurace. Instalátor sám nic nestahuje.

## 2. GNOME — přiřazení Print Screen

Nejprve ověř typ relace:

```sh
echo "$XDG_SESSION_TYPE"
```

Pro v0.1 musí jít o `x11`. Pokud používáš Wayland, odhlaš se, na přihlašovací obrazovce GNOME/GDM vyber dostupnou relaci „Ubuntu on Xorg“ (je-li nainstalovaná) a přihlas se. Toto je dočasné omezení ScreenCraftu, nikoli doporučení měnit zabezpečení systému.

1. Nastavení → Klávesnice → Zobrazit a přizpůsobit zkratky (View and Customize Shortcuts).
2. V kategorii Snímky obrazovky (Screenshots) odstraň kolizi výchozího Print Screen, případně zvol jinou zkratku.
3. Vlastní klávesové zkratky (Custom Shortcuts) → Přidat.
4. Název `ScreenCraft`, příkaz zadej s absolutní cestou, např. `/home/USER/.local/bin/screencraft --cursor` (nahraď USER skutečným jménem). Nevyžaduje shell.
5. Přiřaď `Print`, případně `Ctrl+Print`, `Alt+Print` nebo `Shift+Print`, pokud je kombinace volná.

ScreenCraft sám neregistruje hotkey, není trvale v paměti. Při odinstalaci zkratku odstraň ručně nebo obnov výchozí.

## 3. Konfigurace

`$XDG_CONFIG_HOME/screencraft/config.ini`, jinak `~/.config/screencraft/config.ini`. Soubor se nemusí vytvořit.

```ini
directory=~/Pictures/Screenshots
cursor=false
sound=true
```

Prázdné řádky a komentáře `#`/`;` jsou povolené. Boolean `true`/`false`; neznámé nebo neplatné položky jsou chybou. CLI má přednost. `~/` expanduje HOME i bez shellu. Relativní cílová cesta se vztahuje k pracovnímu adresáři procesu. Výstupní PNG má oprávnění 0600, adresáře vzniknou podle umask.

```sh
screencraft
screencraft --cursor
screencraft --no-cursor
screencraft --dir ~/Screenshots
screencraft --cursor --dir ~/Screenshots
screencraft --silent
screencraft --help
screencraft --version
```

Při úspěchu stdout obsahuje cestu uloženého PNG. Chyba jde na stderr a vrací 1. Selhání audia po úspěšném zápisu je varování a návratový kód zůstává 0. Zvuk je originální 120ms dvoutónová FM syntéza v duchu OPL-3 (nikoli emulace čipu). Používá ALSA `default` PCM; na desktopu může být směrován přes PipeWire/PulseAudio. Není zaručen zvuk na každé konfiguraci; `--silent` backend vůbec neotevírá.

## 4. Build a testy

```sh
# Rust stable již na PATH, nebo explicitní cesta k rozbalenému toolchainu:
RUST_TOOLCHAIN_DIR=/path/to/rust-toolchain ./build.sh
# s PATH nastaveným na příslušný toolchain:
./tests/run.sh
python3 tests/benchmark.py target/release/screencraft BENCHMARK_RAW.json
```

Pro build je potřeba systémový linker (např. gcc/binutils) a uvedené dynamické knihovny. Pro testy Python 3 (pouze stdlib), Xvfb, GNU time a ALSA runtime. Nejde o aplikační Cargo dependencies. Testy vytvářejí izolovaný X server, nikdy nezachycují skutečnou plochu. Xvfb lokální socket, TCP vypnutý. Benchmark je syntetický; viz BENCHMARK.md a REPORT.md.

## 5. Odinstalace

```sh
./uninstall.sh
```

Zůstává konfigurace i screenshoty. Klávesovou zkratku odstraň ručně.
