//! Z54-Nachweis (PC, 640×360 wie am Board): Suche im Startmenü. Startmenü →
//! „Suchen...“ (Touch); ohne Eingabe stehen die zuletzt benutzten Programme
//! da; Eingabe über die Bildschirmtastatur filtert; Tipp auf den Treffer
//! startet das Programm und merkt es als zuletzt benutzt.

use desktop::gesten::Gesten;
use desktop::suche;
use desktop::tastatur::{HOEHE, tastenmitte};
use kern::{KernAlloc, sys};
use std::path::Path;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn bis(mut f: impl FnMut() -> bool, was: &str) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "Zeitüberschreitung: {was}; Fenster {:?}", sys::fenster_liste().iter().map(|w| w.titel.clone()).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Finger {
    g: Gesten,
    t: u64,
}

impl Finger {
    fn tippen(&mut self, (x, y): (i32, i32)) {
        let mut d = 0;
        while d <= 80 {
            self.g.schritt(self.t + d, [Some((x, y)), None]);
            d += 50;
            std::thread::sleep(Duration::from_millis(5));
        }
        self.t += 130;
        self.g.schritt(self.t, [None, None]);
        std::thread::sleep(Duration::from_millis(60));
        self.t += 100;
        self.g.schritt(self.t, [None, None]);
        self.t += 600;
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn foto(name: &str) {
    std::thread::sleep(Duration::from_millis(400));
    let (w, h, px) = sys::foto();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/erwartet");
    desktop::bild_schreiben(&dir.join(format!("{name}.png")), &spatz::image::encode_png(w, h, &px));
}

fn offen(titel: &str) -> bool {
    sys::fenster_liste().iter().any(|w| w.titel == titel)
}

fn knopf(titel: &str, id: u32) -> (i32, i32) {
    kern::kern_abschnitt(|| {
        kern::fenster::mit_welt(|w| {
            let s = w.fenster_liste().into_iter().find(|f| f.titel == titel).unwrap_or_else(|| panic!("Fenster {titel}")).slot;
            let fe = w.slots[s].as_ref().unwrap().fenster.as_ref().unwrap();
            let k = fe.knoepfe.iter().find(|k| k.id == id).unwrap_or_else(|| panic!("Knopf {id} in {titel}"));
            (fe.x + k.x + k.w / 2, fe.y + k.y + k.h / 2)
        })
    })
}

fn tippen_text(f: &mut Finger, text: &str) {
    std::thread::sleep(Duration::from_millis(300));
    let y_unten = 360 - desktop::shell::LEISTE_H - HOEHE;
    let oben = match sys::tastatur_soll().1 {
        Some(c) if c.y1 > y_unten && c.y0 >= HOEHE => 0,
        Some(c) if c.y1 > y_unten => (c.y1 + 2).min(360 - HOEHE),
        _ => y_unten,
    };
    for c in text.chars() {
        let (_, x, y) = tastenmitte(c, 640).unwrap_or_else(|| panic!("keine Taste für {c}"));
        f.tippen((x, oben + y));
    }
}

fn treffer_mitte(i: usize) -> (i32, i32) {
    let (x, y, w, h) = suche::treffer_lage(i, 640);
    (x + w / 2, y + h / 2)
}

fn suche_oeffnen(f: &mut Finger) {
    desktop::shell::starten("@menu");
    bis(|| offen("ESP32-OS"), "Startmenü");
    std::thread::sleep(Duration::from_millis(500));
    f.tippen(desktop::shell::menue_eintrag_mitte("@suche").expect("Eintrag Suchen"));
    bis(|| offen("Search"), "Suche");
    std::thread::sleep(Duration::from_millis(500));
}

#[test]
fn suche_per_touch() {
    let wurzel = std::env::temp_dir().join(format!("esp32os_z54_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&wurzel);
    std::fs::create_dir_all(wurzel.join("settings")).unwrap();
    std::fs::write(wurzel.join("settings/esp32os.ini"), "[system]\nsetup=1\nwidgets=0\nrecent=uhr,rechner\n").unwrap();
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::datei::einhaengen("/sys", &wurzel);
    kern::datei::einhaengen("/rd/1", &wurzel);
    kern::zeit::zone_setzen(3600, true);
    kern::zeit::unix_setzen(kern::zeit::utc_aus_lokal(kern::zeit::tage_aus_datum(2026, 12, 21) * 86_400 + 7 * 3600 + 12 * 60 + 5));
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    kern::starte_name("@start").unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    let mut f = Finger { g: Gesten::default(), t: 1000 };

    // Startmenü: „Suchen...“ steht zuerst
    desktop::shell::starten("@menu");
    bis(|| offen("ESP32-OS"), "Startmenü");
    foto("z54_menue");
    desktop::shell::starten("@menu");
    bis(|| !offen("ESP32-OS"), "Startmenü zu");

    suche_oeffnen(&mut f);
    // ohne Eingabe: zuletzt benutzt zuerst
    bis(|| suche::angezeigt().starts_with("uhr,rechner,"), "zuletzt benutzt");
    foto("z54_suche_leer");
    tippen_text(&mut f, "kal");
    bis(|| suche::angezeigt() == "kalender", "Treffer kal");
    foto("z54_suche_kal");
    f.tippen(treffer_mitte(0));
    bis(|| offen("Calendar"), "Kalender gestartet");
    bis(|| !offen("Search"), "Suche zu");
    let ini = std::fs::read_to_string(wurzel.join("settings/esp32os.ini")).unwrap();
    assert!(ini.contains("recent=kalender,uhr,rechner"), "{ini}");
    f.tippen(knopf("Calendar", 1));
    bis(|| !offen("Calendar"), "Kalender zu");

    // wieder öffnen: Kalender jetzt vorne; deutscher Name findet auch
    suche_oeffnen(&mut f);
    bis(|| suche::angezeigt().starts_with("kalender,uhr,rechner"), "zuletzt neu");
    tippen_text(&mut f, "rechn");
    bis(|| suche::angezeigt().starts_with("rechner"), "Treffer rechn");
    // nichts gefunden, dann Schliessen
    tippen_text(&mut f, "q");
    bis(|| suche::angezeigt().is_empty(), "nichts gefunden");
    foto("z54_suche_nichts");
    f.tippen(knopf("Search", 2));
    bis(|| !offen("Search"), "Suche geschlossen");
}
