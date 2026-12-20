//! Z46: Netzwerk-Werkzeuge per Touch (PC, nur 127.0.0.x – nie das echte
//! Netz): Info, Ping, Gerätesuche, Antippen eines Geräts prüft seine Ports.

use desktop::gesten::Gesten;
use desktop::netzwerk::{FX, FY, PRUEF_PORT, REITER, START, ZEILE_H, ZEILE_Y, ZUSATZ_PORT, test_bereich_setzen, zuletzt};
use kern::{KernAlloc, sys};
use std::path::Path;
use std::sync::atomic::Ordering;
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

fn wert(feld: &str) -> String {
    zuletzt().split(", ").find_map(|s| s.strip_prefix(feld).map(|v| v.trim().to_string())).unwrap_or_default()
}

#[test]
fn netzwerk_per_touch() {
    let wurzel = std::env::temp_dir().join("esp32os_netzwerk_test");
    let _ = std::fs::remove_dir_all(&wurzel);
    std::fs::create_dir_all(wurzel.join("settings")).unwrap();
    std::fs::write(wurzel.join("settings/esp32os.ini"), "[system]\nsetup=1\nlanguage=de\n").unwrap();
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::datei::einhaengen("/sys", &wurzel);
    kern::datei::einhaengen("/rd/1", &wurzel);
    // eigener Dienst auf 127.0.0.1 (Ping, Gerät und offener Port)
    let dienst = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = dienst.local_addr().unwrap().port();
    PRUEF_PORT.store(port, Ordering::Relaxed);
    ZUSATZ_PORT.store(port, Ordering::Relaxed);
    test_bereich_setzen([127, 0, 0, 1], 3);
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    kern::starte_name("@start").unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    assert!(kern::datei::starten("/sys/netzwerk", "127.0.0.1") > 0);
    bis(|| wert("Reiter") == "0", "offen", 10);
    assert_eq!(wert("Ziel"), "127.0.0.1", "Ziel aus dem Argument");
    foto("z46_info");

    let mut f = Finger { g: Gesten::default(), t: 1000 };
    let reiter = |i: i32| (REITER.0 + i * 108, REITER.1, REITER.2, REITER.3);
    f.tippen(reiter(1));
    bis(|| wert("Reiter") == "1", "Ping", 5);
    f.tippen(START);
    bis(|| wert("Ping") == "10/10", "zehn Antworten", 30);
    foto("z46_ping");

    f.tippen(reiter(2));
    bis(|| wert("Reiter") == "2", "Geräte", 5);
    f.tippen(START);
    bis(|| wert("Geräte") == "127.0.0.1", "ein Gerät (nur 127.0.0.1 lauscht)", 30);
    foto("z46_geraete");

    // Gerät antippen: Ports dieses Geräts
    f.tippen((4, ZEILE_Y, 400, ZEILE_H - 2));
    bis(|| wert("Reiter") == "3", "Ports", 5);
    bis(|| wert("Offen").split(' ').any(|p| p == port.to_string()), "eigener Port offen", 30);
    std::thread::sleep(Duration::from_millis(9000));
    foto("z46_ports");
    drop(dienst);
}
