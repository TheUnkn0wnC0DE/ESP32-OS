//! Z59-Nachweis (PC, 640×360): Nachrichten (RSS) per Touch. Startmenü →
//! Mehr → Nachrichten; die Vorgabe-Feeds laden (feste Antworten statt
//! Netz), Liste blättern, Meldung öffnen und im Text blättern, Fehler beim
//! zweiten Feed, Feed über das Reiter-Menü entfernen, neuen Atom-Feed über
//! die Bildschirmtastatur anlegen.

use desktop::gesten::Gesten;
use desktop::rss;
use desktop::tastatur::{HOEHE, tastenmitte};
use kern::{KernAlloc, sys};
use std::path::Path;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn rss_feed() -> String {
    let mut s = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><rss version="2.0"><channel><title>Tagesschau</title>"#);
    for i in 1..=12 {
        let text = if i == 5 {
            (1..=40).map(|k| format!("Satz {k} der langen Meldung mit etwas mehr Text.")).collect::<Vec<_>>().join(" ")
        } else {
            format!("Kurzer Text zur Meldung {i}.")
        };
        s.push_str(&format!(
            "<item><title>Meldung {i}: Wichtiges &amp; Neues aus aller Welt</title><link>https://example.org/{i}</link><description><![CDATA[<p>{text}</p>]]></description><pubDate>Mon, 21 Dec 2026 {:02}:30:00 +0100</pubDate></item>",
            8 + i % 10
        ));
    }
    s + "</channel></rss>"
}

struct Fest;
impl kern::abruf::Abrufer for Fest {
    fn text(&self, url: &str) -> Result<(i32, String), String> {
        if url.contains("tagesschau.de") {
            return Ok((200, rss_feed()));
        }
        if url.contains("srf.ch") {
            return Ok((404, String::new()));
        }
        if url == "https://example.org/feed" {
            return Ok((200, r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Beispiel</title><entry><title>Atom eins</title><link href="https://example.org/a1"/><summary>Erster Eintrag</summary><updated>2026-12-21T07:00:00Z</updated></entry><entry><title>Atom zwei</title><link href="https://example.org/a2"/><summary>Zweiter</summary></entry></feed>"#.into()));
        }
        Err(format!("unbekannt: {url}"))
    }
}

fn bis(mut f: impl FnMut() -> bool, was: &str) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "Zeitüberschreitung: {was}; Zustand {}; Fenster {:?}", rss::zuletzt(), sys::fenster_liste().iter().map(|w| w.titel.clone()).collect::<Vec<_>>());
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

fn tippe(f: &mut Finger, text: &str) {
    bis(|| sys::tastatur_soll().0, "Tastatur erscheint");
    std::thread::sleep(Duration::from_millis(300));
    let y_unten = 360 - desktop::shell::LEISTE_H - HOEHE;
    let oben = match sys::tastatur_soll().1 {
        Some(c) if c.y1 > y_unten && c.y0 >= HOEHE => 0,
        Some(c) if c.y1 > y_unten => (c.y1 + 2).min(360 - HOEHE),
        _ => y_unten,
    };
    let sonder = |n: &str| {
        let (x, y) = desktop::tastatur::sondertaste(n, 640);
        (x, oben + y)
    };
    for c in text.chars() {
        let (ebene, x, y) = tastenmitte(c, 640).unwrap_or_else(|| panic!("keine Taste für {c}"));
        match ebene {
            // Umschalt gilt für eine Taste
            "gross" => {
                f.tippen(sonder("shift"));
                f.tippen((x, oben + y));
            }
            "sonder" => {
                f.tippen(sonder("123"));
                f.tippen((x, oben + y));
                f.tippen(sonder("123"));
            }
            _ => f.tippen((x, oben + y)),
        }
    }
}

const DIALOG_OK: (i32, i32) = (20 + 5 + 380 + 45, 48 + 3 + 21);

fn kontext_eintrag(i: u32) -> (i32, i32) {
    kern::kern_abschnitt(|| {
        kern::fenster::mit_welt(|w| {
            let fe = w
                .fenster_liste()
                .into_iter()
                .filter_map(|f| w.slots[f.slot].as_ref().and_then(|z| z.fenster.as_ref()))
                .find(|fe| fe.titel.is_empty() && fe.w == 180)
                .expect("Kontextmenü");
            let k = fe.knoepfe.iter().find(|k| k.id == 10 + i).expect("Eintrag");
            (fe.x + k.x + k.w / 2, fe.y + k.y + k.h / 2)
        })
    })
}

fn ini(wurzel: &Path) -> String {
    std::fs::read_to_string(wurzel.join("settings/esp32os.ini")).unwrap_or_default()
}

#[test]
fn nachrichten_per_touch() {
    let wurzel = std::env::temp_dir().join(format!("esp32os_z59_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&wurzel);
    std::fs::create_dir_all(wurzel.join("settings")).unwrap();
    std::fs::write(wurzel.join("settings/esp32os.ini"), "[system]\nsetup=1\nwidgets=0\n").unwrap();
    assert!(kern::abruf::abrufer_setzen(Box::new(Fest)));
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::datei::einhaengen("/sys", &wurzel);
    kern::datei::einhaengen("/rd/1", &wurzel);
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    kern::starte_name("@start").unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    let mut f = Finger { g: Gesten::default(), t: 1000 };

    // Startmenü → Mehr Programme → Nachrichten (RSS)
    f.tippen((40, 340));
    std::thread::sleep(Duration::from_millis(500));
    f.tippen(desktop::shell::menue_eintrag_mitte("@mehr").expect("Mehr"));
    std::thread::sleep(Duration::from_millis(600));
    f.tippen(desktop::shell::menue_eintrag_mitte_in("mehr", "rss").expect("rss in Mehr"));
    bis(|| offen("News (RSS)"), "Fenster");
    bis(|| rss::zuletzt().starts_with("Feed 0, Meldungen 12,"), "Tagesschau geladen");
    foto("z59_liste");

    // blättern: Pfeil runter → ab Meldung 5
    f.tippen(rss::knopf_mitte(rss::K_RUNTER));
    bis(|| rss::zuletzt().contains("oben 4,"), "geblättert");
    // erste sichtbare Zeile = Meldung 5 (langer Text)
    f.tippen(rss::knopf_mitte(rss::K_MELDUNG));
    bis(|| rss::zuletzt().contains("offen Some(4)"), "Meldung offen");
    foto("z59_meldung");
    f.tippen(rss::knopf_mitte(rss::K_RUNTER));
    bis(|| !rss::zuletzt().ends_with("Text 0"), "im Text geblättert");
    foto("z59_meldung_weiter");
    // 64 Bit: kein Browser → Meldung statt Absturz
    f.tippen(rss::knopf_mitte(rss::K_BROWSER));
    bis(|| rss::meldung() == "No browser on this device", "ohne Browser eine Meldung");
    f.tippen(rss::knopf_mitte(rss::K_ZURUECK));
    bis(|| rss::zuletzt().contains("offen None"), "zurück zur Liste");

    // zweiter Feed: HTTP 404 → Meldung, keine Liste
    f.tippen(rss::knopf_mitte(10 + 1));
    bis(|| rss::zuletzt().starts_with("Feed 1, Meldungen 0,"), "SRF gewählt");
    bis(|| rss::meldung().contains("HTTP 404"), "Fehler angezeigt");
    foto("z59_fehler");

    // offenen Reiter antippen → Menü → „Feed entfernen“
    f.tippen(rss::knopf_mitte(10 + 1));
    std::thread::sleep(Duration::from_millis(500));
    foto("z59_reitermenue");
    f.tippen(kontext_eintrag(1));
    bis(|| ini(&wurzel).contains("rss=Tagesschau=https://www.tagesschau.de/xml/rss2/;heise=https://www.heise.de/rss/heise-atom.xml"), "SRF entfernt");

    // „+“: Adresse und Name über die Bildschirmtastatur
    f.tippen(rss::knopf_mitte(rss::K_NEU));
    bis(|| offen("Feed address (e.g. example.org/feed)"), "Dialog Adresse");
    // ohne „https://“: die App ergänzt es
    tippe(&mut f, "example.org/feed");
    foto("z59_neu");
    f.tippen(DIALOG_OK);
    bis(|| offen("Name of the feed"), "Dialog Name");
    f.tippen(DIALOG_OK);
    bis(|| rss::zuletzt().starts_with("Feed 2, Meldungen 2,"), "Atom-Feed geladen");
    assert!(ini(&wurzel).contains(";example.org=https://example.org/feed"), "{}", ini(&wurzel));
    foto("z59_atom");
    f.tippen(rss::knopf_mitte(1));
}

