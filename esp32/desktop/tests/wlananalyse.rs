//! Z45: WLAN-Analyse per Touch (PC, simulierter Funkteil): Kanäle mit
//! Tipp, Liste mit Blättern, Verlauf nach mehreren Suchen, Auto-Suche aus.

use desktop::gesten::Gesten;
use desktop::wlananalyse::{AUTO, FX, FY, REITER, RUNTER, bester_kanal, zuletzt};
use kern::wlan::{Netz, Sicherheit, Simulation};
use kern::{KernAlloc, sys};
use std::path::Path;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn bis(mut f: impl FnMut() -> bool, was: &str, sekunden: u64) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(sekunden), "Zeitüberschreitung: {was}; zuletzt {:?}", zuletzt());
        std::thread::sleep(Duration::from_millis(10));
    }
}

const AX: i32 = FX + 5;
const AY: i32 = FY + 48;

struct Finger {
    g: Gesten,
    t: u64,
}

impl Finger {
    /// Tipp in die Mitte eines Rechtecks im Arbeitsbereich.
    fn tippen(&mut self, (x, y, w, h): (i32, i32, i32, i32)) {
        let p = (AX + x + w / 2, AY + y + h / 2);
        self.g.schritt(self.t, [Some(p), None]);
        std::thread::sleep(Duration::from_millis(5));
        self.t += 80;
        self.g.schritt(self.t, [None, None]);
        std::thread::sleep(Duration::from_millis(40));
        self.t += 700;
        self.g.schritt(self.t, [None, None]);
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn foto(name: &str) {
    std::thread::sleep(Duration::from_millis(300));
    let (w, h, px) = sys::foto();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/erwartet");
    desktop::bild_schreiben(&dir.join(format!("{name}.png")), &spatz::image::encode_png(w, h, &px));
}

fn netz(ssid: &str, rssi: i32, kanal: u8, sicherheit: Sicherheit, ax: bool) -> Netz {
    Netz { ssid: ssid.into(), rssi, kanal, sicherheit, ax }
}

fn wert(feld: &str) -> String {
    let z = zuletzt();
    z.split(", ").find_map(|s| s.strip_prefix(feld).map(|v| v.trim().to_string())).unwrap_or_default()
}

#[test]
fn wlananalyse_per_touch() {
    let wurzel = std::env::temp_dir().join("esp32os_wlananalyse_test");
    let _ = std::fs::remove_dir_all(&wurzel);
    std::fs::create_dir_all(wurzel.join("settings")).unwrap();
    std::fs::write(wurzel.join("settings/esp32os.ini"), "[system]\nsetup=1\nlanguage=de\n").unwrap();
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::datei::einhaengen("/sys", &wurzel);
    kern::datei::einhaengen("/rd/1", &wurzel);
    // Umgebung: zwei Zugangspunkte „Zuhause“, ein verstecktes Netz, ein
    // unsicheres (WPA) und ein offenes
    let netze = vec![
        netz("Zuhause", -48, 6, Sicherheit::Wpa3, true),
        netz("Drucker-4F2A", -60, 11, Sicherheit::Wpa2, false),
        netz("Nachbar", -67, 1, Sicherheit::Wpa2, true),
        netz("Zuhause", -70, 6, Sicherheit::Wpa3, true),
        netz("Café Gast", -72, 11, Sicherheit::Offen, false),
        netz("", -75, 3, Sicherheit::Wpa2, false),
        netz("Büro", -80, 6, Sicherheit::Wpa2Wpa3, false),
        netz("Laden", -88, 9, Sicherheit::Wpa, false),
    ];
    let tipp = bester_kanal(&netze);
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    kern::starte_name("@start").unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    // Board (20.12.): gleich nach dem Start ist der Funkteil noch nicht da –
    // die App wartet und sucht, sobald er bereit ist
    kern::starte_name("wlananalyse").unwrap();
    bis(|| wert("Auto") == "an", "offen", 10);
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(wert("Suchen"), "0", "ohne Funkteil keine Suche");
    assert_eq!(wert("Auto"), "an", "wartet weiter");
    assert!(kern::wlan::treiber_setzen(Box::new(Simulation::neu(netze.into_iter().map(|n| (n, "geheim".to_string())).collect()))));
    bis(|| wert("Suchen") == "1", "erste Suche, sobald der Funkteil da ist", 10);
    assert_eq!(wert("Netze"), "8", "alle Funde, auch versteckt und doppelt");
    assert_eq!(wert("Tipp"), tipp.to_string());
    assert_eq!(tipp, 1, "1 ist am ruhigsten (6 und 11 belegt)");
    foto("z45_kanaele");

    let mut f = Finger { g: Gesten::default(), t: 1000 };
    let reiter = |i: i32| (REITER.0 + i * 124, REITER.1, REITER.2, REITER.3);
    f.tippen(reiter(1));
    bis(|| wert("Reiter") == "1", "Liste", 5);
    foto("z45_liste");
    f.tippen(RUNTER);
    bis(|| wert("oben") == "2", "geblättert (8 Netze, 6 Zeilen)", 5);

    f.tippen(reiter(2));
    bis(|| wert("Reiter") == "2", "Verlauf", 5);
    bis(|| wert("Suchen").parse::<u32>().unwrap_or(0) >= 3, "Auto-Suche alle 5 s", 20);
    foto("z45_verlauf");

    f.tippen(AUTO);
    bis(|| wert("Auto") == "aus", "Auto-Suche aus", 5);
    let s = wert("Suchen");
    std::thread::sleep(Duration::from_millis(6000));
    assert_eq!(wert("Suchen"), s, "angehalten: keine weitere Suche");
    f.tippen(AUTO);
    bis(|| wert("Auto") == "an" && wert("Suchen") != s, "wieder an: sucht sofort", 10);
}
