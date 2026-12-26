# firmware

ESP-IDF firmware for the Waveshare ESP32-P4-WIFI6-Touch-LCD-5: display (MIPI-DSI, PPA scaling), touch, audio, Wi-Fi through the ESP32-C6 (`esp_hosted`), microSD, flash file systems, OTA slots and the hardware JPEG decoder. It hosts the ESP32-OS kernel (`../kern`) and desktop (`../desktop`); Doom and Quake are built as separate images (`doomapp`, `quakeapp`). This is its own Cargo workspace with a pinned toolchain (`rust-toolchain.toml`).

## Boards

| | Waveshare ESP32-P4-WIFI6-Touch-LCD-5 (default) | Guition JC4880P443C_I_W (`--features guition`) |
|---|---|---|
| Panel | HX8394, 720×1280; desktop ×2 | ST7701, 480×800; desktop ×1.25 with black bars |
| Console | UART (“USB TO UART”) | USB Serial/JTAG |
| Flash | 32 MB, `partitions.csv` | 16 MB, `partitions_guition.csv`: two OS slots of 5.8 MB, 768 KB `daten` |
| Updates over Wi-Fi | from GitHub releases | from GitHub releases (files starting with `guition-`); `ESP32OS_UPDATE_REPO` selects your own repository for either board |

Board differences live in `src/board/` and `src/serial/`. The Guition build also needs `sdkconfig.defaults.guition`; a mismatch with the Cargo feature is a compile error.

**Waveshare ESP32-P4-WIFI6-Touch-LCD-10.1** (experimental, contributed by erni4711): JD9365 panel, 800×1280, 32 MB flash. The desktop is drawn ×2 with 40-pixel bars. It builds only with `bauen_flashen.ps1 -Board waveshare-lcd-x` (Cargo feature `waveshare-lcd-x`, `sdkconfig.defaults.lcd-x`, `extra_components_lcd_x.toml`) into its own folder and uses Waveshare's board package for the display. The contributor checked display and touch on one board; the maintainer has only built it. The battery level is estimated from the voltage at GPIO 20 (divider 200 kΩ / 100 kΩ); a plausible value does not prove that a battery is connected. There are no release files, and updates over Wi-Fi are off. Never flash the images of another board. A printable stand is in [`../gehaeuse/lcd-x-stand`](../gehaeuse/lcd-x-stand).

**Room sensor (optional, all boards):** an SHT3x (SHT30/31/35 module) on the I²C pins (GPIO 7 SDA, GPIO 8 SCL, 3.3 V, address 0x44) shows the temperature and humidity of the room in Weather. It is looked for once at start-up; without it nothing runs. Contributed by erni4711.

Build and flash on macOS or Linux (the first two boards; needs rustup, `cargo install ldproxy espflash --locked`, LLVM, perl and Python 3 with Pillow):

```sh
./build_flash.sh --board guition                                # build all images
./build_flash.sh --board guition --port /dev/cu.usbmodem101     # build and flash
```

Release files for the web flasher (`docs/flasher/`, which lets users pick their board):

* **Waveshare:** `release_paket.ps1` (Windows) writes `manifest.json`, the images and `SHA256SUMS`.
* **Guition:** `./build_flash.sh --board guition --release <version>` writes the same set with a `guition-` prefix to `release/guition/v<version>/`. It publishes nothing.

Upload either or both sets to the same GitHub release, then run `gh workflow run flasher.yml --ref main`. The page disables a board whose manifest is missing.

Build and flash for Waveshare on Windows (PowerShell):

```powershell
powershell -File esp32\firmware\bauen_flashen.ps1 -NurBauen              # build all images
powershell -File esp32\firmware\bauen_flashen.ps1 -Nur esp32os -Port COM3 # build and flash the OS only
powershell -File esp32\firmware\bauen_flashen.ps1 -Board waveshare-lcd-x -Nur esp32os -NurBauen # experimental 10.1-inch board
powershell -File esp32\firmware\release_paket.ps1 -Version 1.0           # release package into release\
```

`-Release` refuses Wi-Fi test credentials and development switches and checks the finished images. Flash layout: `partitions.csv`. Serial tools: `seriell_log.py` (log), `bildschirmfoto.py` (framebuffer screenshots); further helpers are in `werkzeuge/`.

## Developer OTA

Developer builds can enable ESPHome-compatible TCP OTA with `-Developer` in `bauen_flashen.ps1` or `--developer` in `build_flash.sh`. It is not enabled in release builds. The OTA password is stored locally, must be 16-64 ASCII letters/digits, and the network transfer is not encrypted; only use it on a trusted network because an attacker able to redirect traffic could replace firmware after authentication.
