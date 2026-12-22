//! Z90-Nachweis (PC): Mitteilungen bleiben nach dem Verschwinden in einer
//! Liste, die Schnelleinstellungen zeigen sie (blättern, löschen); solange
//! etwas ungelesen ist, zeigt die Taskleiste einen Punkt.

use desktop::gesten::Gesten;
use desktop::notify::{UNGELESEN, verlauf};
use desktop::schnell::K_LEEREN;
use kern::{KernAlloc, sys};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn da(name: &str) -> bool {
    kern::liste().iter().any(|p| p.name == name && !p.endet)
}

fn bis(mut f: impl FnMut() -> bool, was: &str) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "Zeitüberschreitung: {was}; {:?}", verlauf());
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Farbe des Punkts rechts oben neben der Uhr.
fn punkt() -> u32 {
    let (w, h, px) = sys::foto();
    px[(h - desktop::shell::LEISTE_H as usize + 13) * w + w - 13]
}

#[test]
fn mitteilungen_bleiben_in_der_liste() {
    let wurzel = std::env::temp_dir().join("esp32os_z90_test");
    let _ = std::fs::remove_dir_all(&wurzel);
    std::fs::create_dir_all(wurzel.join("settings")).unwrap();
    std::fs::write(wurzel.join("settings/esp32os.ini"), "[system]\nsetup=1\n").unwrap();
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::datei::einhaengen("/sys", &wurzel);
    kern::datei::einhaengen("/rd/1", &wurzel);
    // feste Zeit (Dienstag, 22.12.2026 14:35)
    kern::zeit::zone_setzen(3600, true);
    kern::zeit::unix_setzen(kern::zeit::utc_aus_lokal(kern::zeit::tage_aus_datum(2026, 12, 22) * 86_400 + 14 * 3600 + 35 * 60 + 5));
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    kern::starte_name("@start").unwrap();
    std::thread::sleep(Duration::from_millis(2000));

    // ohne Mitteilungen: Schnelleinstellungen wie immer, ohne Karte
    kern::starte_name("@schnell").unwrap();
    bis(|| desktop::ui::knopf_holen("@schnell", 2).is_some(), "Schnelleinstellungen");
    let breite = || sys::fenster_liste().iter().find(|f| f.titel == "@schnell").map(|f| kern::vorschau::lage(f.slot).unwrap().2);
    let schmal = breite().unwrap();
    assert!(desktop::ui::knopf_mitte("@schnell", K_LEEREN).is_none());
    kern::starte_name("@schnell").unwrap();
    bis(|| !da("@schnell"), "zu");
    let ohne = punkt();

    for i in 1..=5 {
        kern::datei::starten("/sys/@notify", &format!("\"Nummer {i}\\nText dazu\" -tI"));
        bis(|| verlauf().len() == i, "gemerkt");
    }
    let v = verlauf();
    assert_eq!((v[0].titel.as_str(), v[0].text.as_str(), v[0].symbol), ("Nummer 5", "Text dazu", Some('I')));
    assert_eq!(UNGELESEN.load(Relaxed), 5);
    bis(|| !da("@notify"), "alle verschwunden");
    bis(|| punkt() != ohne, "Punkt bei der Uhr");

    // der Tipp auf die Uhr zeigt sie (sonst öffnet er den Kalender)
    for tasten in [0, 1, 0] {
        sys::eingabe::maus(600, 336, tasten);
        std::thread::sleep(Duration::from_millis(50));
    }
    bis(|| desktop::ui::knopf_holen("@schnell", K_LEEREN).is_some(), "mit Liste");
    assert!(!da("kalender"));
    assert!(breite().unwrap() > schmal + 300, "breiter mit der Karte");
    assert_eq!(UNGELESEN.load(Relaxed), 0, "gelesen");
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(punkt(), ohne, "Punkt weg");
    let foto = |name: &str| {
        let (w, h, px) = sys::foto();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/erwartet");
        desktop::bild_schreiben(&dir.join(format!("{name}.png")), &spatz::image::encode_png(w, h, &px));
    };
    foto("z90_mitteilungen");
    // blättern (Wischen über der Liste)
    let mut g = Gesten::default();
    let mut t = 1000;
    for i in 0..=8 {
        g.schritt(t, [Some((200, 290 - 12 * i)), None]);
        t += 25;
        std::thread::sleep(Duration::from_millis(20));
    }
    g.schritt(t, [None, None]);
    std::thread::sleep(Duration::from_millis(400));
    foto("z90_geblaettert");
    // löschen
    let (x, y) = desktop::ui::knopf_holen("@schnell", K_LEEREN).unwrap();
    t += 1000;
    for (d, p) in [(0, Some((x, y))), (60, Some((x, y))), (140, None), (900, None)] {
        g.schritt(t + d, [p, None]);
        std::thread::sleep(Duration::from_millis(30));
    }
    bis(|| verlauf().is_empty(), "geleert");
    bis(|| desktop::ui::knopf_mitte("@schnell", K_LEEREN).is_none(), "Knopf weg");
    assert!(da("@schnell"));
    // Review 22.12.: ein zweiter Tipp auf die Uhr öffnet den Kalender, die
    // Schnelleinstellungen bleiben nicht dahinter stehen (Regler)
    for tasten in [0, 1, 0] {
        sys::eingabe::maus(600, 336, tasten);
        std::thread::sleep(Duration::from_millis(50));
    }
    bis(|| da("kalender") && !da("@schnell"), "Kalender statt Schnelleinstellungen");
}
