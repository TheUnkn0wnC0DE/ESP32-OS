//! Z72 (Review): Wischen über der Titelliste des Musikplayers blättert.
//! Vorher fehlte die Ereignismaske – ab dem sechsten Titel kam man nur mit
//! „nächster“ hin.

use desktop::gesten::Gesten;
use desktop::musik::{FX, FY, titel_mitte, zustand};
use kern::{KernAlloc, sys};
use std::path::Path;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn bis(mut f: impl FnMut() -> bool, was: &str) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "Zeitüberschreitung: {was}; {:?}", zustand());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn titelliste_wischen() {
    let wurzel = std::env::temp_dir().join(format!("esp32os_z72m_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&wurzel);
    let musik = wurzel.join("sd/ESP32-OS/Musik");
    std::fs::create_dir_all(&musik).unwrap();
    std::fs::create_dir_all(wurzel.join("sys/settings")).unwrap();
    std::fs::write(wurzel.join("sys/settings/esp32os.ini"), "[system]\nsetup=1\nwidgets=0\n").unwrap();
    let ton = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/daten/Testton 1.mp3");
    for i in 1..=8 {
        std::fs::copy(&ton, musik.join(format!("Titel {i}.mp3"))).unwrap();
    }
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::datei::einhaengen("/sys", &wurzel.join("sys"));
    kern::datei::einhaengen("/rd/1", &wurzel.join("sys"));
    kern::datei::einhaengen("/sd0/1", &wurzel.join("sd"));
    kern::starte_name("musik").unwrap();
    bis(|| sys::fenster_liste().iter().any(|w| w.titel == "Music"), "Fenster");
    std::thread::sleep(Duration::from_millis(400));

    let mut g = Gesten::default();
    let (x, y) = titel_mitte(0);
    let (x, y) = (FX + 5 + x, FY + 48 + y);
    let mut t = 1000;
    // dreimal nach oben wischen: ganz unten stehen die Titel 4 bis 8
    for _ in 0..3 {
        for i in 0..=12 {
            g.schritt(t, [Some((x, y + 120 - 10 * i)), None]);
            t += 20;
            std::thread::sleep(Duration::from_millis(8));
        }
        g.schritt(t, [None, None]);
        t += 800;
        std::thread::sleep(Duration::from_millis(400));
    }
    for d in [0, 50] {
        g.schritt(t + d, [Some((x, y)), None]);
        std::thread::sleep(Duration::from_millis(5));
    }
    g.schritt(t + 100, [None, None]);
    std::thread::sleep(Duration::from_millis(60));
    g.schritt(t + 200, [None, None]);
    bis(|| zustand().0 == "Titel 4.mp3", "erste Zeile ist nach dem Wischen Titel 4");
}
