//! Z34: Minenfeld per Touch gewinnen (feste Saat, alle Felder ohne Mine
//! antippen) – die Bestzeit steht danach in der Leiste und in den
//! Einstellungen (`best_minefield`) und bleibt nach „Neues Spiel“.

use desktop::gesten::Gesten;
use desktop::minenfeld::{FX, FY, K_NEU, SPALTEN, Spiel, ZEILEN, feld_mitte, knopf_mitte, zuletzt};
use kern::{KernAlloc, sys};
use std::path::Path;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn bis(mut f: impl FnMut() -> bool, was: &str) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "Zeitüberschreitung: {was}; zuletzt {:?}", zuletzt());
        std::thread::sleep(Duration::from_millis(10));
    }
}

const AX: i32 = FX + 5;
const AY: i32 = FY + 48;

/// Kurzer Tipp auf (x, y).
fn tippen(g: &mut Gesten, t: &mut u64, x: i32, y: i32) {
    g.schritt(*t, [Some((x, y)), None]);
    std::thread::sleep(Duration::from_millis(5));
    *t += 80;
    g.schritt(*t, [None, None]);
    std::thread::sleep(Duration::from_millis(40));
    *t += 100;
    g.schritt(*t, [None, None]);
    *t += 600;
    std::thread::sleep(Duration::from_millis(40));
}

#[test]
fn minenfeld_gewinnen_bestzeit() {
    let wurzel = std::env::temp_dir().join("esp32os_minenfeld_bestzeit_test");
    let _ = std::fs::remove_dir_all(&wurzel);
    std::fs::create_dir_all(wurzel.join("settings")).unwrap();
    std::fs::write(wurzel.join("settings/esp32os.ini"), "[system]\nsetup=1\nlanguage=de\n").unwrap();
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::datei::einhaengen("/sys", &wurzel);
    kern::datei::einhaengen("/rd/1", &wurzel);
    desktop::konfig::laden();
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    kern::starte_name("@start").unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    const SAAT: u32 = 0x00C0_FFEE;
    desktop::minenfeld::SAAT.store(SAAT, core::sync::atomic::Ordering::Relaxed);
    kern::starte_name("minenfeld").unwrap();
    bis(|| zuletzt().contains("Bereit"), "Spiel offen");
    assert!(zuletzt().contains("Beste 0"), "noch keine Bestzeit: {}", zuletzt());
    // Gleiches Spiel nebenher: weiss, wo die Minen liegen
    let mut modell = Spiel::neu(SAAT);
    let mut g = Gesten::default();
    let mut t = 1000u64;
    let mut tipp = |modell: &mut Spiel, x: usize, y: usize| {
        let vorher = modell.offene();
        assert!(modell.aufdecken(x, y));
        let (px, py) = feld_mitte(x, y);
        tippen(&mut g, &mut t, AX + px, AY + py);
        let soll = format!("offen {}", modell.offene());
        bis(|| zuletzt().starts_with(&soll), &format!("Feld ({x}, {y}) offen ({vorher} → {})", modell.offene()));
    };
    tipp(&mut modell, 7, 4);
    for y in 0..ZEILEN {
        for x in 0..SPALTEN {
            if !modell.mine[y][x] && !modell.offen[y][x] {
                tipp(&mut modell, x, y);
            }
        }
    }
    bis(|| zuletzt().contains("Gewonnen"), "gewonnen");
    // Z36: alle Minen mit Fahne
    assert!(zuletzt().contains(&format!("Fahnen {}", desktop::minenfeld::MINEN)), "Fahnen auf allen Minen: {}", zuletzt());
    let beste: u32 = zuletzt().split(", ").find_map(|s| s.strip_prefix("Beste ")).and_then(|n| n.parse().ok()).unwrap();
    assert!(beste >= 1, "Bestzeit gesetzt: {}", zuletzt());
    let ini = || std::fs::read_to_string(wurzel.join("settings/esp32os.ini")).unwrap_or_default();
    bis(|| ini().contains(&format!("best_minefield={beste}")), "Bestzeit gespeichert");
    std::thread::sleep(Duration::from_millis(300));
    let (w, h, px) = sys::foto();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/erwartet");
    desktop::bild_schreiben(&dir.join("minenfeld_bestzeit.png"), &spatz::image::encode_png(w, h, &px));
    // Neues Spiel: Bestzeit bleibt stehen
    let (x, y) = knopf_mitte(K_NEU);
    tippen(&mut g, &mut t, AX + x, AY + y);
    bis(|| zuletzt().contains("Bereit") && zuletzt().contains(&format!("Beste {beste}")), "neues Spiel mit Bestzeit");
    eprintln!("Minenfeld: {}", zuletzt());
}
