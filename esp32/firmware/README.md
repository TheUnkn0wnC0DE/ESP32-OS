# firmware

### Optional native apps and ESPHome-compatible OTA

Build an OS image with `-NativeApps -Nur esp32os` for trusted storage apps;
see [the app SDK](../apps/README.md). Add `-ESPHomeOta` to enable the TCP
push-OTA service on port 3232. It stays disabled until a separate 16–64
character ASCII alphanumeric password is set in **Settings → System**.
The password is stored unencrypted in system settings. An empty password,
with confirmation, disables the service.

The service writes the inactive OS slot for the standard Waveshare and
Guition layouts and rejects other layouts. Supply only an uncompressed OS
image for the exact board; the board identity does not distinguish OS and
game images. ESPHome protocol v2 with SHA-256 authentication is required.
Uploads are not encrypted or authenticated end-to-end: use a trusted,
isolated network. The changed layouts and hardware have not been verified.
Create the ignored `secrets.yaml` next to `esphome-ota.yaml` with
`esp32os_ota_password`, then upload the matching image using:

```powershell
python -m esphome upload esp32\firmware\esphome-ota.yaml --file C:\path\esp32os.bin --device DEVICE_IP --ota-platform esphome
```

FTP is disabled by default; when enabled it gives anonymous read/write access
to internal storage and the microSD card under `/sdcard`. Use trusted networks
only. This may expose settings and credentials.

Internal storage is not automatically formatted if mounting fails; the error is
logged and storage remains unavailable until the problem is resolved.

ESP-IDF firmware for the Waveshare ESP32-P4-WIFI6-Touch-LCD-5: display (MIPI-DSI, PPA scaling), touch, audio, Wi-Fi through the ESP32-C6 (`esp_hosted`), microSD, flash file systems, OTA slots and the hardware JPEG decoder. It hosts the ESP32-OS kernel (`../kern`) and desktop (`../desktop`); Doom and Quake are built as separate images (`doomapp`, `quakeapp`). This is its own Cargo workspace with a pinned toolchain (`rust-toolchain.toml`).

## Boards

| | Waveshare ESP32-P4-WIFI6-Touch-LCD-5 (default) | Guition JC4880P443C_I_W (`--features guition`) |
|---|---|---|
| Panel | HX8394, 720×1280; desktop ×2 | ST7701, 480×800; desktop ×1.25 with black bars |
| Console | UART (“USB TO UART”) | USB Serial/JTAG |
| Flash | 32 MB, `partitions.csv` | 16 MB, `partitions_guition.csv`: two OS slots and 768 KB `daten` |
| Updates over Wi-Fi | from GitHub releases | off by default, because the releases are built for the Waveshare board. `ESP32OS_UPDATE_REPO` enables them for your own repository |

Board differences live in `src/board/` and `src/serial/`. The Guition build also needs `sdkconfig.defaults.guition`; a mismatch with the Cargo feature is a compile error.

Build and flash on macOS or Linux (either board; needs rustup, `cargo install ldproxy espflash --locked`, LLVM, perl and Python 3 with Pillow):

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
powershell -File esp32\firmware\bauen_flashen.ps1 -Board waveshare-lcd-x -Nur esp32os -NurBauen # experimental 10.1-inch OS
powershell -File esp32\firmware\release_paket.ps1 -Version 1.0           # release package into release\
```

The experimental LCD-X 10.1-inch build uses the Waveshare BSP and JD9365
800×1280 panel, with its own build directory. Desktop display and touch have
been checked on one board; other functionality remains unverified. Default
OTA and app-store downloads are disabled. The normal release images and
previously installed images for other boards must not be used on it.
Its onboard 200 kΩ / 100 kΩ divider connects the battery to GPIO20. Battery
level is estimated from voltage, not measured by a fuel gauge; verify the
reading against a multimeter. A plausible voltage alone does not prove that a
battery is connected.

For an experimental native-resolution desktop that composes strips directly
into an LCD-X display back buffer, set both build-time variables before the
LCD-X build:

```powershell
$env:ESP32OS_NATIVE_LCD_X = '1'
$env:ESP32OS_DIRECT_LCD_X = '1'
.\esp32\firmware\bauen_flashen.ps1 -Board waveshare-lcd-x -Nur esp32os -NurBauen
```

This skips the two full-screen compositor buffers, but windows still have
their own pixel buffers. The saved memory is shared between the system heap
and program pool. The back-buffer path is experimental; unset both variables
to build the standard desktop. On one board, touch worked and Settings and
Browser opened sequentially. Browser started with a reduced heap, so complex
pages may run out of memory. Longer-running and multi-window behavior remain
unverified. The optional board regression script
[`lcd_x_browser_lauf.ps1`](../werkzeuge/board/lcd_x_browser_lauf.ps1) requires
a separate autopilot build; it resets the board but does not flash it.

An optional SHT3x-D sensor at I²C address `0x44` can share the LCD-X bus
(SDA GPIO7, SCL GPIO8). Power it at the voltage required by the module and
ensure its I²C signals are 3.3 V compatible. Switch off power before wiring
unless the hardware explicitly supports hot-plugging. Weather shows indoor
temperature and humidity without Wi-Fi or a configured location; it detects
the sensor and retries after disconnection. Sensor operation is not yet
verified on hardware.

For anonymous FTP access to internal storage and the SD card, connect to Wi-Fi and enable FTP in
Settings → Storage. Connect an FTP client to the displayed address on port
21 using username `anonymous` (any password). Active and passive FTP modes
are supported. FTP is off
after every reboot. It supports one client at a time; files can be read,
uploaded, renamed and deleted. Disabling FTP interrupts active transfers.
FTP is unencrypted and anyone on the network can read, modify or delete
files and settings: use it only on a trusted network, and turn it off afterwards.

`-Release` refuses Wi-Fi test credentials and development switches and checks the finished images. Flash layout: `partitions.csv`. Serial tools: `seriell_log.py` (log), `bildschirmfoto.py` (framebuffer screenshots); further helpers are in `werkzeuge/`.
