# firmware

ESP-IDF firmware for the boards below: display (MIPI-DSI, tiles through the 2D-DMA), touch, audio, Wi-Fi through the ESP32-C6 (`esp_hosted`), microSD, flash file systems, OTA slots and the hardware JPEG decoder. It hosts the ESP32-OS kernel (`../kern`) and desktop (`../desktop`); Doom and Quake are built as separate images (`doomapp`, `quakeapp`). This is its own Cargo workspace with a pinned toolchain (`rust-toolchain.toml`).

## Boards

| | Waveshare ESP32-P4-WIFI6-Touch-LCD-5 (default) | Guition JC4880P443C_I_W (`--features guition`) |
|---|---|---|
| Panel | HX8394, 720×1280, 66.1 Hz; drawn natively (scale 2) | ST7701, 480×800, 60.5 Hz; drawn natively (scale 1.25) |
| Console | UART (“USB TO UART”) | USB Serial/JTAG |
| Flash | 32 MB, `partitions.csv` | 16 MB, `partitions_guition.csv`: two OS slots of 5.8 MB, 768 KB `daten` |
| Updates over Wi-Fi | from GitHub releases | from GitHub releases (files starting with `guition-`); `ESP32OS_UPDATE_REPO` selects your own repository for either board |

Board differences live in `src/board/` and `src/serial/`. The Guition build also needs `sdkconfig.defaults.guition`; a mismatch with the Cargo feature is a compile error.

**Waveshare ESP32-P4-WIFI6-Touch-LCD-4.3** (experimental, chip revision v3.x, tested on v3.2). Run `./build_flash.sh --board waveshare-43` on macOS or Linux with the dependencies below. This builds a 32 MB layout with UART logging, a 480×800 ST7701 display, GT911 touch and a desktop scale of 1.25. The panel settings follow [Waveshare’s board package](https://components.espressif.com/components/waveshare/waveshare_boards/versions/0.3.9) and use an active-low backlight. Keep a full backup of the original flash before installing. Upstream OTA updates are disabled for this board. The 4.3-inch Guition images use different pins, flash capacity and chip revisions.

**Waveshare ESP32-P4-WIFI6-Touch-LCD-10.1** (experimental, contributed by erni4711): JD9365 panel, 800×1280, 32 MB flash. erni4711 runs it on boards with chip revision 1.3 and 3.2 and reports that picture, touch, sound, battery level and the SHT3x sensor work; the maintainer has no such board. Chips with revision v3.x need their own build (`-ChipRevision rev3_x`). The desktop is drawn natively at scale 2 and fills all 1280×800 pixels (not checked on a board yet). It builds only with `bauen_flashen.ps1 -Board waveshare-lcd-x` (Cargo feature `waveshare-lcd-x`, `sdkconfig.defaults.lcd-x`, `extra_components_lcd_x.toml`) into its own folder and uses Waveshare's board package for the display. The battery level is estimated from the voltage at GPIO 20 (divider 200 kΩ / 100 kΩ); a plausible value does not prove that a battery is connected. There are no release files, and updates over Wi-Fi are off. Never flash the images of another board. A printable stand is in [`../gehaeuse/lcd-x-stand`](../gehaeuse/lcd-x-stand).

**Room sensor (optional, all boards):** an SHT3x (SHT30/31/35 module) on the I²C pins (GPIO 7 SDA, GPIO 8 SCL, 3.3 V, address 0x44) shows the temperature and humidity of the room in Weather. It is looked for once at start-up; without it nothing runs. Contributed by erni4711.

Build and flash on macOS or Linux (Guition, Waveshare 4.3-inch and 5-inch boards). Requires rustup, `cargo install ldproxy espflash --locked`, LLVM, perl and Python 3 with Pillow.

```sh
./build_flash.sh --board guition                                # build all images
./build_flash.sh --board guition --port /dev/cu.usbmodem101     # build and flash
```

Release files for the web flasher (`docs/flasher/`, which lets users pick their board):

* **Both boards (Windows):** `release_paket.ps1 -Version <version>` writes `manifest.json`, the images and `SHA256SUMS` for the Waveshare and the same set with a `guition-` prefix for the Guition to `release\v<version>\`.
* **Guition only (macOS or Linux):** `./build_flash.sh --board guition --release <version>` writes the `guition-` set to `release/guition/v<version>/`.

`<version>` must match `VERSION` in `../desktop/src/shell.rs`. Both scripts stop if an image does not fit its slot, and publish nothing.

Upload either or both sets to the same GitHub release, then run `gh workflow run flasher.yml --ref main`. The page disables a board whose manifest is missing.

Build and flash on Windows (PowerShell; without `-Board` for the Waveshare 5-inch board). The requirements are in the [main README](../../README.md#windows-both-boards); the first build fetches the browser sources by itself:

```powershell
powershell -ExecutionPolicy Bypass -File esp32\firmware\bauen_flashen.ps1 -NurBauen              # build all images
powershell -ExecutionPolicy Bypass -File esp32\firmware\bauen_flashen.ps1 -Nur esp32os -Port COM3 # build and flash the OS only
powershell -ExecutionPolicy Bypass -File esp32\firmware\bauen_flashen.ps1 -Board guition -Port COM3 # build and flash the Guition
powershell -ExecutionPolicy Bypass -File esp32\firmware\bauen_flashen.ps1 -Board waveshare-lcd-x -Nur esp32os -NurBauen # experimental 10.1-inch board
powershell -ExecutionPolicy Bypass -File esp32\firmware\bauen_flashen.ps1 -Board waveshare-lcd-x -ChipRevision rev3_x -NurBauen # the same for chip revision v3.x
powershell -ExecutionPolicy Bypass -File esp32\firmware\release_paket.ps1 -Version <version>     # release files of both boards into release\
```

`-ChipRevision rev3_x` is for ESP32-P4 chips with revision v3.x on the two Waveshare boards (`espflash board-info` shows it; the default is v1.x). It builds into its own folder and marks the images, so that a v1.x chip refuses them. On the 5-inch board it has not been tested. Contributed by erni4711.

`-Release` refuses Wi-Fi test credentials and development switches and checks the finished images. Flash layout: `partitions.csv`. Serial tools: `seriell_log.py` (log), `bildschirmfoto.py` (framebuffer screenshots); further helpers are in `werkzeuge/`.
