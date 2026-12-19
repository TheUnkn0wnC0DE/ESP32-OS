# Storage apps and fonts

ESP32-OS loads trusted RV32 `.eapp` programs from `/sys/apps` and
`/sd0/1/ESP32-OS/apps`. The Storage apps launcher and file manager start them.
Build the OS with `-NativeApps -Nur esp32os`; without that opt-in native
execution is rejected. This relaxes PSRAM execution protection globally:
apps are not sandboxed and must be trusted.

The C ABI is in `include/esp32os_app.h`; the Rust SDK and example are in
`rust/`. Each app's writable data is kept alongside it in `<app>.eapp.data`.

## Rust counter example

Install Rust and the `riscv32imac-unknown-none-elf` target, then run from the
repository root:

```powershell
rustup target add riscv32imac-unknown-none-elf
.\esp32\apps\rust\build.ps1
cargo run --manifest-path esp32\kern\Cargo.toml --example check_app -- esp32\target\native-rust-apps\rust-counter.eapp
```

The build produces `esp32\target\native-rust-apps\rust-counter.eapp`.
Enable FTP in **Settings → Storage** and copy the file to `/apps` on the
server, creating that directory if necessary. Alternatively, copy it to
`ESP32-OS/apps` on microSD. Open **Storage apps**, refresh, and select the
sample, or open the file in File Manager. Increment changes the count; Save
persists it in `rust-counter.eapp.data/count.bin` next to the app.

FTP is anonymous and unencrypted; use a trusted network and disable it after
the transfer. Native apps run without isolation and can affect the system.
Only run `.eapp` files from sources you trust.

An `.eapp` must be a validated ABI-1 RV32IMAC ELF, with a maximum file size
of 256 KiB and loaded image size of 128 KiB. Passing the checker validates
the image format, not the app's behavior or trustworthiness.

To build the C example, put the ESP RISC-V toolchain on `PATH` and run:

```powershell
cmake -S esp32\apps -B esp32\target\native-c-apps -G Ninja -DCMAKE_TOOLCHAIN_FILE=toolchain.cmake
cmake --build esp32\target\native-c-apps
```

Linked Rust programs can load HATIFNT2 fonts using `kern::bitmap_font::Font`.
Native apps can use the optional ABI-1 font extension: test `struct_size`
before accessing the appended C callbacks, or call `App::load_font` from
Rust. The loader reads font names from `/sys/fonts` (FTP `/fonts`); it
reports missing, invalid, oversized, and allocation failures. Existing ABI-1
apps work with the extended table, and the Rust SDK rejects font calls on
older firmware. Font allocations count against the app's heap.
C apps using only the original ABI should check `ESP32OS_APP_BASE_API_SIZE`
rather than `sizeof(esp32os_api)` to remain compatible with older firmware.

To convert a locally licensed TrueType/OpenType font to an antialiased bitmap:

```powershell
python esp32\apps\generate_font.py C:\path\font.ttf C:\path\font-20.hbf --size 20
```

The converter requires Pillow and fontTools. Supply and distribute fonts only
under their respective licenses.
