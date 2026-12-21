//! Z63-Nachweis (PC, 640×360): Schach per Touch. Start → Spiele → Schach
//! setzt eine gespeicherte Partie fort (Schäfermatt in einem Zug: Dh5xf7#);
//! „Neues Spiel“, e2 antippen (Feld grün, Zielpunkte), e4 antippen, der
//! Computer antwortet; „Zurück“ nimmt beides zurück; Umwandlung a7-a8 mit
//! Auswahl „Springer“ im Menü; „Schwarz spielen“ dreht das Brett, der
//! Computer eröffnet; die Partie steht in der Konfiguration.

use desktop::gesten::Gesten;
use desktop::schach::{self, FX, FY, K_FARBE, K_NEU, K_ZURUECK, feld_mitte, knopf_mitte, zuletzt};
use kern::{KernAlloc, sys};
use std::path::Path;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn bis(mut f: impl FnMut() -> bool, was: &str) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(15), "Zeitüberschreitung: {was}; zuletzt {:?}", zuletzt());
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Finger {
    g: Gesten,
    t: u64,
}

impl Finger {
    fn tippen(&mut self, (x, y): (i32, i32)) {
        for d in [0, 50] {
            self.g.schritt(self.t + d, [Some((x, y)), None]);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.t += 100;
        self.g.schritt(self.t, [None, None]);
        std::thread::sleep(Duration::from_millis(60));
        self.t += 100;
        self.g.schritt(self.t, [None, None]);
        self.t += 600;
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn skin() -> i32 {
    kern::kern_abschnitt(|| kern::fenster::mit_welt(|w| w.skin.hoehe))
}

/// Arbeitsbereich → Bildschirm.
fn b((x, y): (i32, i32)) -> (i32, i32) {
    (FX + 5 + x, FY + skin() + y)
}

fn foto(name: &str) {
    std::thread::sleep(Duration::from_millis(400));
    let (w, h, px) = sys::foto();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/erwartet");
    desktop::bild_schreiben(&dir.join(format!("{name}.png")), &spatz::image::encode_png(w, h, &px));
}

fn pixel((x, y): (i32, i32)) -> u32 {
    let (w, _, px) = sys::foto();
    px[(y * w as i32 + x) as usize] & 0xFF_FFFF
}

/// Farben gleich bis auf die Rundung des Bildspeichers.
fn nah(a: u32, b: u32) -> bool {
    (0..3).all(|i| ((a >> (8 * i) & 255) as i32 - (b >> (8 * i) & 255) as i32).abs() <= 8)
}

fn offen() -> bool {
    sys::fenster_liste().iter().any(|w| w.titel == "Chess")
}

fn ini(wurzel: &Path) -> String {
    std::fs::read_to_string(wurzel.join("settings/esp32os.ini")).unwrap_or_default()
}

#[test]
fn schach_per_touch() {
    let wurzel = std::env::temp_dir().join(format!("esp32os_z63_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&wurzel);
    std::fs::create_dir_all(wurzel.join("settings")).unwrap();
    std::fs::write(
        wurzel.join("settings/esp32os.ini"),
        "[system]\nsetup=1\nwidgets=0\nschach=1;w;r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 2 4\n",
    )
    .unwrap();
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::datei::einhaengen("/sys", &wurzel);
    kern::datei::einhaengen("/rd/1", &wurzel);
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    kern::starte_name("@start").unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    let mut f = Finger { g: Gesten::default(), t: 1000 };

    // Start → Spiele → Schach
    f.tippen((40, 340));
    std::thread::sleep(Duration::from_millis(500));
    f.tippen(desktop::shell::menue_eintrag_mitte("@spiele").expect("Spiele"));
    std::thread::sleep(Duration::from_millis(600));
    f.tippen(desktop::shell::menue_eintrag_mitte_in("spiele", "schach").expect("schach"));
    bis(|| offen() && zuletzt().contains("Zug 0, DuDran"), "gespeicherte Partie");

    // Matt in einem Zug: Dh5xf7#
    f.tippen(b(feld_mitte("h5", true)));
    f.tippen(b(feld_mitte("f7", true)));
    bis(|| zuletzt().contains("Vorbei, Some(Matt), Qh5xf7#"), "Matt");
    foto("z63_matt");
    // nach dem Ende bewegt sich nichts mehr
    f.tippen(b(feld_mitte("e1", true)));
    f.tippen(b(feld_mitte("e2", true)));
    assert!(zuletzt().starts_with("Zug 1, Vorbei"), "{}", zuletzt());

    // Neues Spiel: e2 wählen – Feld grün, Punkt auf e4
    f.tippen(b(knopf_mitte(K_NEU)));
    bis(|| zuletzt().starts_with("Zug 0, DuDran"), "neues Spiel");
    f.tippen(b(feld_mitte("e2", true)));
    std::thread::sleep(Duration::from_millis(300));
    let (ex, ey) = b(feld_mitte("e2", true));
    assert!(nah(pixel((ex - 13, ey - 13)), 0x8CC56B), "e2 gewählt: {:06X}", pixel((ex - 13, ey - 13)));
    assert!(nah(pixel(b(feld_mitte("e4", true))), 0x5A7D45), "Zielpunkt e4");
    assert!(!nah(pixel(b(feld_mitte("e5", true))), 0x5A7D45), "kein Punkt auf e5");
    foto("z63_auswahl");
    f.tippen(b(feld_mitte("e4", true)));
    bis(|| zuletzt().starts_with("Zug 2, DuDran"), "Computer antwortet");
    foto("z63_partie");
    assert!(ini(&wurzel).contains("schach=1;w;"), "gespeichert");
    assert!(!ini(&wurzel).contains("schach=1;w;rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP"), "nicht mehr die Startstellung");

    // Review Z63: der Verlauf übersteht Schliessen und Öffnen
    let schliessen = |f: &mut Finger| {
        let xy = kern::kern_abschnitt(|| {
            kern::fenster::mit_welt(|w| {
                let fe = w
                    .fenster_liste()
                    .into_iter()
                    .filter_map(|f| w.slots[f.slot].as_ref().and_then(|z| z.fenster.as_ref()))
                    .find(|fe| fe.titel == "Chess")
                    .expect("Fenster");
                let k = fe.knoepfe.iter().find(|k| k.id == 1).expect("Schliessen");
                (fe.x + k.x + k.w / 2, fe.y + k.y + k.h / 2)
            })
        });
        f.tippen(xy);
        bis(|| !offen(), "geschlossen");
    };
    let vorher = zuletzt();
    schliessen(&mut f);
    kern::starte_name("schach").unwrap();
    bis(|| offen() && zuletzt() == vorher, "Partie mit letztem Zug wieder da");

    // Zurück: eigener Zug und Antwort
    f.tippen(b(knopf_mitte(K_ZURUECK)));
    bis(|| zuletzt().starts_with("Zug 0, DuDran"), "zurückgenommen");
    assert!(ini(&wurzel).contains("schach=1;w;rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"));

    // Umwandlung: Partie mit Bauer auf a7 laden (Fenster neu öffnen)
    schliessen(&mut f);
    desktop::konfig::schach_setzen("1;w;4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
    kern::starte_name("schach").unwrap();
    bis(|| offen() && zuletzt().contains("Zug 0, DuDran"), "Umwandlungsstellung");
    f.tippen(b(feld_mitte("a7", true)));
    f.tippen(b(feld_mitte("a8", true)));
    // Menü: Dame, Turm, Läufer, Springer
    let menue = || {
        kern::kern_abschnitt(|| {
            kern::fenster::mit_welt(|w| {
                let fe = w
                    .fenster_liste()
                    .into_iter()
                    .filter_map(|f| w.slots[f.slot].as_ref().and_then(|z| z.fenster.as_ref()))
                    .find(|fe| fe.titel.is_empty() && fe.w == 180)?;
                let k = fe.knoepfe.iter().find(|k| k.id == 13)?;
                Some((fe.x + k.x + k.w / 2, fe.y + k.y + k.h / 2))
            })
        })
    };
    bis(|| menue().is_some(), "Umwandlungsmenü");
    foto("z63_umwandlung");
    f.tippen(menue().unwrap());
    // König und Springer gegen König: Remis
    bis(|| zuletzt().contains("Vorbei, Some(Material)"), "umgewandelt, zu wenig Material");
    assert!(ini(&wurzel).contains("schach=1;w;N"), "Springer auf a8: {}", ini(&wurzel));
    assert!(ini(&wurzel).contains(";a7a8n"), "Zug gespeichert: {}", ini(&wurzel));

    // Schwarz spielen: Brett gedreht, Computer eröffnet mit Weiss
    f.tippen(b(knopf_mitte(K_FARBE)));
    bis(|| zuletzt().starts_with("Zug 1, DuDran"), "Computer eröffnet");
    assert!(ini(&wurzel).contains("schach=1;b;"));
    // nur der Zug des Computers: nichts zurückzunehmen (er zöge sonst gleich
    // wieder)
    let eroeffnet = zuletzt();
    f.tippen(b(knopf_mitte(K_ZURUECK)));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(zuletzt(), eroeffnet);
    // auf dem gedrehten Brett tippen: e7–e5
    f.tippen(b(feld_mitte("e7", false)));
    f.tippen(b(feld_mitte("e5", false)));
    bis(|| zuletzt().starts_with("Zug 3, DuDran"), "e7-e5 und Antwort");
    let s = ini(&wurzel);
    let zuege = s.lines().find(|l| l.starts_with("schach=")).and_then(|l| l.rsplit(';').next()).unwrap_or("").to_string();
    assert_eq!(zuege.split(' ').nth(1), Some("e7e5"), "{s}");
    // Brett gedreht: die schwarzen Figuren stehen unten (e8 unter e1)
    let (_, y_e8) = feld_mitte("e8", false);
    let (_, y_e1) = feld_mitte("e1", false);
    assert!(y_e8 > y_e1, "schwarz unten");
    assert!(pixel(b(feld_mitte("e8", false))) & 0xFF_FFFF != pixel(b(feld_mitte("e4", false))) & 0xFF_FFFF, "Figur auf e8");
    foto("z63_schwarz");
    let _ = schach::START;
}
