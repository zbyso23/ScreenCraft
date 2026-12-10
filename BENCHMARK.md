# ScreenCraft — naměřené benchmarky

## 0.4.0 — resident hotkeys

Izolované Xvfb 640×480, crop 80×60, sound=false, Rust 1.100.1 release, Debian 13. `tests/resident_benchmark.py`, `RESIDENT_BENCHMARK_RAW.json`.

| Metrika | Hodnota |
|---|---:|
| Idle CPU (5.00 s, /proc ticks) | 0.0 % jednoho jádra |
| RSS v klidu | 2344 KiB (2.29 MiB) |
| RSS po 10 snímcích | 2476 KiB |
| Klávesa → publikované PNG, medián / max | 40.72 / 41.91 ms |

Latence obsahuje XTest a polling testovacího harnessu, nikoliv čistou latenci capture enginu; CPU 0 ticků není záruka absolutně nulové režie. Bez fyzického desktopu.

## Historické benchmarky 0.1

Prostředí: Debian 13 kontejner, AMD EPYC 9V74, Xvfb 24-bit TrueColor, overlay filesystem, Rust 1.100.1 stable release (LTO, stripped). 5 samostatných procesů na rozlišení, medians. `--silent`, bez kurzoru, deterministické 32×32 barevné bloky. Není to fyzický desktop ani N4020.

| Rozlišení | Celý proces ms | Capture ms | Convert ms | PNG ms | Buffered writes ms | Save overhead ms | Peak RSS MiB | PNG B |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1366×768 | 26.181 | 13.598 | 1.070 | 5.753 | 0.011 | 1.515 | 9.66 | 30624 |
| 1920×1080 | 47.927 | 27.775 | 1.777 | 12.080 | 0.027 | 1.830 | 17.53 | 61666 |
| 2560×1440 | 57.702 | 30.480 | 3.208 | 19.760 | 0.072 | 1.283 | 29.79 | 103872 |
| 3840×2160 | 96.506 | 32.267 | 7.348 | 50.036 | 0.218 | 1.337 | 65.05 | 237471 |

Velikost binárky: **440120 B (429.8 KiB)**.

Capture zahrnuje inicializaci X11, detekci monitoru, XGetImage a synchronizaci. PNG čas zahrnuje zlib a formátování chunků bez pixel conversion a měřeného buffered write. Buffered writes zahrnují kopírování do bufferu a případný systémový zápis. Save overhead zahrnuje otevření, flush, fsync, publikaci a synchronizaci adresáře; není čistým měřením rychlosti disku. Celkový proces měřen zvenčí včetně spuštění a ukončení. Mediány jednotlivých fází nemusejí přesně odpovídat mediánu celku. Peak RSS měřeno GNU time a může zahrnovat krátkodobé Xlib alokace.

Nejde o SLA. Přirozené fotografie/šum, jiný disk, aktivní desktop a zvuk změní latence i velikosti. S aktivním zvukem přibude 120ms syntéza/přehrávání plus inicializace; wall-clock zvuku na fyzickém zařízení neměřen. Zvukový timeout 450ms je pojistka, ne garantovaný přehrávací čas.

Raw hodnoty všech 20 běhů: `BENCHMARK_RAW.json`. Opakování: `python3 tests/benchmark.py target/release/screencraft BENCHMARK_RAW.json`.
