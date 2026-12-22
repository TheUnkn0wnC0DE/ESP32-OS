//! Einstellungen (P3) – nativ im KolibriOS-Stil. Startseite mit Kacheln,
//! je Bereich eine Seite mit „<“ zurück: Anzeige (Helligkeit), Ton
//! (Lautstärke + Probeton), Akku, Datum/Uhrzeit (manuell; NTP folgt mit
//! WLAN), Touch (Touchpad-Modus, Tastaturlayout), Hintergrund (Verläufe,
//! Bild aus Datei), Speicherplatz (SD, intern), Sprache (Auftrag 12.1),
//! WLAN (W3: Netze suchen, verbinden, gemerkte Netze vergessen), System
//! (U1: Version, nach Updates suchen, installieren).
//! Alles wird sofort in `/sys/settings/esp32os.ini` gespeichert (`konfig`).

use crate::konfig::{self, Hintergrund, VERLAEUFE};
use crate::shell::{LEISTE_H, bild_auf, symbol};
use core::sync::atomic::Ordering::Relaxed;
use kern::sprache::{Sprache, t};
use kern::{sys, zeit};

pub const ZURUECK: u32 = 2;
/// Kacheln: 200 + Index (eigener Bereich, kollidiert mit keinem anderen Knopf).
pub const KACHEL: u32 = 200;
pub const MINUS: u32 = 20;
pub const PLUS: u32 = 21;
/// Datum/Uhrzeit: Plus = 30 + Feld, Minus = 40 + Feld, Übernehmen 50.
pub const FELD_PLUS: u32 = 30;
pub const FELD_MINUS: u32 = 40;
pub const UEBERNEHMEN: u32 = 50;
/// Datum/Uhrzeit: Internetzeit ein/aus.
pub const NTP: u32 = 51;
pub const TOUCHPAD: u32 = 60;
/// Anzeige: Bildschirm um 180° drehen (Y10).
pub const DREHEN: u32 = 62;
pub const LAYOUT: u32 = 61;
/// Hintergrund: Verlauf 70 + i, Bild 79.
pub const VERLAUF: u32 = 70;
pub const BILD: u32 = 79;
/// Sprache: 80 Englisch, 81 Deutsch.
pub const SPRACHE: u32 = 80;
/// WLAN-Liste: Knöpfe ab 110 (siehe `wlan`).
pub const WLAN: u32 = 110;
/// Sichtbare Netze auf der WLAN-Seite.
pub const WLAN_ZEILEN: usize = 4;
/// System (U1): nach Updates suchen, installieren.
pub const UPDATE_SUCHEN: u32 = 160;
/// Z51/Z67: Always-on an/aus, PIN festlegen/entfernen, jetzt sperren.
pub const ALWAYS_ON: u32 = 181;
pub const PIN: u32 = 182;
pub const JETZT_SPERREN: u32 = 183;
/// Z67: „Sperren nach“ 190 + Index in `konfig::SPERREN_WAHL` (190 = Aus).
pub const SPERREN: u32 = 190;
/// Sperrbildschirm aus (= „Sperren nach: Aus“).
pub const SPERRE: u32 = SPERREN;
/// Lage eines Knopfs der Seite Energie (x, y, w, h): drei Zeilen mit
/// Beschriftung links (Sperren nach, Licht aus / Always-on nach,
/// Ruhezustand), darunter Always-on, PIN, Jetzt sperren.
pub fn energie_knopf_lage(id: u32) -> (i32, i32, i32, i32) {
    let zeile = |y: i32, i: u32| (160 + i as i32 * 78, y, 74, 40);
    match id {
        id if (SPERREN..SPERREN + 6).contains(&id) => zeile(58, id - SPERREN),
        id if (AUS..AUS + 6).contains(&id) => zeile(104, id - AUS),
        id if (RUHE..RUHE + 5).contains(&id) => zeile(150, id - RUHE),
        id => (10 + id.saturating_sub(ALWAYS_ON).min(2) as i32 * 206, 200, 200, 40),
    }
}
/// Z53: dunkles Design an/aus (Seite Anzeige, neben „Drehen“).
pub const DUNKEL: u32 = 175;
/// Z50: Widgets an/aus (170 + Index in `widgets::ALLE`).
pub const WIDGET: u32 = 170;
/// Lage des Widget-Schalters `i` auf der Seite Anzeige (x, y, w, h).
pub fn widget_knopf_lage(i: usize) -> (i32, i32, i32, i32) {
    (110 + i as i32 * 128, 224, 120, 36)
}
pub const UPDATE_INSTALLIEREN: u32 = 161;
/// Z78, Seite Speicher: jetzt sichern, zurückholen, automatisch.
pub const SICHERN: u32 = 165;
pub const ZURUECKHOLEN: u32 = 166;
pub const AUTO_SICHERN: u32 = 167;
/// Lage dieser Knöpfe (x, y, w, h).
pub fn sicherung_knopf_lage(id: u32) -> (i32, i32, i32, i32) {
    (10 + (id - SICHERN) as i32 * 206, 200, 200, 40)
}

const HG: u32 = 0xF0F0F0;
const BLAU: u32 = 0x3A7AC0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seite {
    Start,
    Anzeige,
    Ton,
    Akku,
    Zeit,
    Touch,
    Hintergrund,
    Speicher,
    Sprache,
    Energie,
    Wlan,
    System,
    /// Q2: Ort der Wetter-App (startet die Ortssuche im Programm „wetter“)
    Wetter,
}

/// Kacheln der Startseite: (Seite, englisch, deutsch, Symbol in icons32).
pub const KACHELN: [(Seite, &str, &str, usize); 12] = [
    (Seite::Anzeige, "Display", "Anzeige", 7),
    (Seite::Ton, "Sound", "Ton", 64),
    (Seite::Akku, "Battery", "Akku", 121),
    (Seite::Zeit, "Date & time", "Datum & Zeit", 52),
    (Seite::Touch, "Touch", "Touch", 54),
    (Seite::Hintergrund, "Wallpaper", "Hintergrund", 46),
    (Seite::Speicher, "Storage", "Speicher", 50),
    (Seite::Sprache, "Language", "Sprache", 69),
    (Seite::Energie, "Power", "Energie", 119),
    (Seite::Wlan, "Wi-Fi", "WLAN", 33),
    (Seite::System, "System", "System", 113),
    (Seite::Wetter, "Weather", "Wetter-Ort", 128),
];

/// Kachelgrösse und -lage (Arbeitsbereich 630×259, 6 × 2).
pub const KW: i32 = 98;
pub const KH: i32 = 117;
pub fn kachel_lage(i: usize) -> (i32, i32) {
    (6 + (i as i32 % 6) * (KW + 6), 8 + (i as i32 / 6) * (KH + 8))
}

/// Energie: „Bildschirm aus“ 90 + i, „Ruhezustand“ 100 + i.
pub const AUS: u32 = 90;
pub const RUHE: u32 = 100;

fn dauer(s: u32) -> String {
    match s {
        0 => t("Never", "Nie").to_string(),
        s if s < 60 => format!("{s} s"),
        s => format!("{} min", s / 60),
    }
}

/// Datum/Uhrzeit-Felder: Tag, Monat, Jahr, Stunde, Minute.
pub const FELDER: usize = 5;
pub fn feld_x(i: usize) -> i32 {
    10 + i as i32 * 120
}

struct Zustand {
    /// Kachelsymbole 48 px, einmal skaliert (schnelles Neuzeichnen: während
    /// des Zeichnens sind die Knöpfe kurz weg, ein Tipp ginge verloren).
    symbole: Vec<kolibri::dekoder::Rgba>,
    seite: Seite,
    /// Eingestellte Ortszeit (Tag, Monat, Jahr, Stunde, Minute).
    zeit: [i64; FELDER],
    meldung: String,
    wlan: crate::wlan::Liste,
    /// System (U1): gefundene neuere Version, Stand der Suche/Installation.
    update: Option<kern::aktualisierung::Freigabe>,
    update_text: String,
    /// Z78: Zurückholen einmal angetippt (der zweite Tipp gilt)
    zurueck_frage: bool,
    /// Die Meldung ist kein Fehler (blau statt rot)
    meldung_gut: bool,
}

fn text(x: i32, y: i32, s: &str, farbe: u32) {
    // nicht über den rechten Fensterrand (lange Fehlertexte beim Update)
    let s: String = s.chars().take(((629 - x).max(0) / 8) as usize).collect();
    let s = s.as_str();
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn knopf(id: u32, x: i32, y: i32, w: i32, h: i32, farbe: u32, beschriftung: &str, tf: u32) {
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, farbe);
    let n = beschriftung.chars().count() as i32 * 8;
    text(x + (w - n) / 2, y + (h - 16) / 2, beschriftung, tf);
}

/// Ortszeit als Felder; Uhr nicht gestellt (vor 2020) → 01.01.2026 12:00.
pub fn ortszeit_felder() -> [i64; FELDER] {
    felder_von_utc(zeit::unix())
}

/// UTC → Ortszeit-Felder (Z78).
pub fn felder_von_utc(utc: i64) -> [i64; FELDER] {
    let l = zeit::lokal(utc);
    let (y, m, d) = zeit::datum_aus_tagen(l.div_euclid(86_400));
    if y < 2020 {
        return [1, 1, 2026, 12, 0];
    }
    let s = l.rem_euclid(86_400);
    [i64::from(d), i64::from(m), y, s / 3600, s / 60 % 60]
}

fn monatstage(y: i64, m: i64) -> i64 {
    let erster = zeit::tage_aus_datum(y, m as u32, 1);
    let naechster = if m == 12 { zeit::tage_aus_datum(y + 1, 1, 1) } else { zeit::tage_aus_datum(y, m as u32 + 1, 1) };
    naechster - erster
}

/// Feld `i` um `d` ändern (mit Umlauf, Tag passend zum Monat).
pub fn feld_aendern(z: &mut [i64; FELDER], i: usize, d: i64) {
    let (min, max) = match i {
        0 => (1, monatstage(z[2], z[1])),
        1 => (1, 12),
        2 => (2020, 2099),
        3 => (0, 23),
        _ => (0, 59),
    };
    let n = max - min + 1;
    z[i] = (z[i] - min + d).rem_euclid(n) + min;
    z[0] = z[0].min(monatstage(z[2], z[1]));
}

/// Ortszeit-Felder → UTC (Zeitzone/Sommerzeit wie `zeit::lokal`).
pub fn felder_zu_utc(z: &[i64; FELDER]) -> i64 {
    let lokal = zeit::tage_aus_datum(z[2], z[1] as u32, z[0] as u32) * 86_400 + z[3] * 3600 + z[4] * 60;
    // Versatz an der gesuchten Stelle (zweimal: Sommerzeit-Grenze)
    let mut utc = lokal - (zeit::lokal(lokal) - lokal);
    utc = lokal - (zeit::lokal(utc) - utc);
    utc
}

pub(crate) fn mb(b: u64) -> String {
    match b {
        b if b >= 10 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 10 << 20 => format!("{} MB", b >> 20),
        b => format!("{} KB", b >> 10),
    }
}

fn regler(wert: u8, min: u8, max: u8, y: i32) {
    knopf(MINUS, 20, y, 64, 48, 0xD8D8D8, "-", 0);
    let n = i32::from(max - min) + 1;
    let bw = 400 / n;
    for i in 0..n {
        let an = i <= i32::from(wert - min);
        sys::rechteck(((100 + i * bw) as u32) << 16 | (bw - 4) as u32, ((y + 8) as u32) << 16 | 32, if an { BLAU } else { 0xC8C8C8 });
    }
    knopf(PLUS, 100 + n * bw + 16, y, 64, 48, 0xD8D8D8, "+", 0);
    text(100, y + 60, &format!("{wert} / {max}"), 0x303030);
}

fn zeichnen(z: &Zustand) {
    let skin = sys::stil(4, 0, 0, &mut []).0 as i32;
    let (w, h) = (630, 360 - LEISTE_H - skin - 5);
    sys::neuzeichnen(1);
    let titel = t("Settings", "Einstellungen");
    sys::fenster(639, (360 - LEISTE_H - 1) as u32, 0x33 << 24 | HG, 0, Some(titel));
    sys::titel(titel);
    sys::rechteck(w as u32, h as u32, HG);
    if z.seite != Seite::Start {
        knopf(ZURUECK, 8, 6, 56, 42, 0xD8D8D8, "<", 0);
        if let Some((_, en, de, _)) = KACHELN.iter().find(|k| k.0 == z.seite) {
            text(76, 19, t(en, de), 0x1A3A6A);
        }
    }
    match z.seite {
        Seite::Start => {
            for (i, (_, en, de, sym)) in KACHELN.iter().enumerate() {
                let (x, y) = kachel_lage(i);
                sys::knopf((x as u32) << 16 | (KW - 1) as u32, (y as u32) << 16 | (KH - 1) as u32, KACHEL + i as u32, 0xFFFFFF);
                let _ = sym;
                bild_auf(&z.symbole[i], x + (KW - 48) / 2, y + 16, |_, _| 0xFFFFFF);
                let name = t(en, de);
                text(x + (KW - 8 * name.chars().count() as i32) / 2, y + 78, name, 0x202020);
            }
        }
        Seite::Anzeige => {
            text(20, 70, t("Brightness", "Helligkeit"), 0x202020);
            regler(konfig::HELLIGKEIT.load(Relaxed), 1, 10, 96);
            // Y10: ganzes Bild samt Touch um 180° drehen (z. B. Board steht
            // auf dem Kopf im Gehäuse); gilt sofort, auch in Doom und Quake
            let an = konfig::GEDREHT.load(Relaxed);
            let a = if an { t("Rotate screen 180 degrees: on", "Bildschirm um 180 Grad drehen: an") } else { t("Rotate screen 180 degrees: off", "Bildschirm um 180 Grad drehen: aus") };
            knopf(DREHEN, 20, 176, 420, 40, if an { BLAU } else { 0xD8D8D8 }, a, if an { 0xFFFFFF } else { 0 });
            let an = kern::dunkel::AN.load(Relaxed);
            let a = if an { t("Dark: on", "Dunkel: an") } else { t("Dark: off", "Dunkel: aus") };
            knopf(DUNKEL, 450, 176, 160, 40, if an { BLAU } else { 0xD8D8D8 }, a, if an { 0xFFFFFF } else { 0 });
            // Z50: Widgets auf dem Desktop einzeln an/aus
            text(20, 234, "Widgets:", 0x202020);
            let bits = crate::widgets::AN.load(Relaxed);
            for (i, k) in crate::widgets::ALLE.iter().enumerate() {
                let (x, y, kw, kh) = widget_knopf_lage(i);
                let an = bits & k.bit() != 0;
                knopf(WIDGET + i as u32, x, y, kw, kh, if an { BLAU } else { 0xD8D8D8 }, k.name(), if an { 0xFFFFFF } else { 0 });
            }
        }
        Seite::Ton => {
            text(20, 70, t("Volume (a test tone plays on change)", "Lautstärke (Probeton beim Ändern)"), 0x202020);
            regler(konfig::LAUTSTAERKE.load(Relaxed), 0, 10, 96);
        }
        Seite::Akku => match konfig::AKKU.load(Relaxed) {
            255 => {
                text(20, 70, t("Battery level: not measurable", "Akkustand: nicht messbar"), 0x202020);
                text(20, 100, t("This board charges the battery but does", "Diese Platine lädt den Akku, misst die"), 0x505050);
                text(20, 120, t("not measure its voltage.", "Spannung aber nicht."), 0x505050);
            }
            p => {
                text(20, 70, &format!("{}: {p} %", t("Battery level", "Akkustand")), 0x202020);
                sys::rechteck(20 << 16 | 400, 100 << 16 | 40, 0xC8C8C8);
                sys::rechteck(20 << 16 | (4 * u32::from(p)).max(1), 100 << 16 | 40, if p < 20 { 0xC03030 } else { 0x3A9A4A });
            }
        },
        Seite::Zeit => {
            let namen = [t("Day", "Tag"), t("Month", "Monat"), t("Year", "Jahr"), t("Hour", "Stunde"), t("Minute", "Minute")];
            for (i, n) in namen.iter().enumerate() {
                let x = feld_x(i);
                text(x + (100 - 8 * n.chars().count() as i32) / 2, 58, n, 0x404040);
                knopf(FELD_PLUS + i as u32, x, 78, 100, 42, 0xD8D8D8, "+", 0);
                let v = if i == 2 { format!("{}", z.zeit[i]) } else { format!("{:02}", z.zeit[i]) };
                // UI: Wert in einem weissen Feld mit Rahmen (stand klein und
                // frei zwischen den Knöpfen, schwer als Wert zu erkennen)
                sys::rechteck((x as u32) << 16 | 100, 123 << 16 | 25, 0xA8A8A8);
                sys::rechteck(((x + 1) as u32) << 16 | 98, 124 << 16 | 23, 0xFFFFFF);
                text(x + (100 - 8 * v.chars().count() as i32) / 2, 127, &v, 0x101010);
                knopf(FELD_MINUS + i as u32, x, 150, 100, 42, 0xD8D8D8, "-", 0);
            }
            knopf(UEBERNEHMEN, 10, 204, 220, 44, BLAU, t("Set clock", "Uhr stellen"), 0xFFFFFF);
            let jetzt = ortszeit_felder();
            let s = format!("{}: {:02}.{:02}.{} {:02}:{:02}", t("Now", "Jetzt"), jetzt[0], jetzt[1], jetzt[2], jetzt[3], jetzt[4]);
            text(246, 19, &s, 0x404040);
            // Internetzeit (W3b): ein/aus, letzter Abgleich
            let an = kern::zeit::ntp_an();
            let status = match (an, kern::zeit::ntp_gestellt_um()) {
                (false, _) => t("Internet time: off", "Internetzeit: aus").to_string(),
                (true, Some(u)) => {
                    let l = zeit::lokal(u).rem_euclid(86_400);
                    format!("{} {:02}:{:02}", t("Internet time: set", "Internetzeit: gestellt"), l / 3600, l / 60 % 60)
                }
                (true, None) if kern::wlan::zustand().verbunden => t("Internet time: on, waiting", "Internetzeit: an, wartet").to_string(),
                (true, None) => t("Internet time: on (needs Wi-Fi)", "Internetzeit: an (braucht WLAN)").to_string(),
            };
            knopf(NTP, 246, 204, 374, 44, if an { BLAU } else { 0xD8D8D8 }, &status, if an { 0xFFFFFF } else { 0 });
        }
        Seite::Touch => {
            let tp = sys::eingabe::touchpad();
            let a = if tp { t("Touchpad mode: on", "Touchpad-Modus: an") } else { t("Touchpad mode: off", "Touchpad-Modus: aus") };
            knopf(TOUCHPAD, 20, 66, 420, 48, if tp { BLAU } else { 0xD8D8D8 }, a, if tp { 0xFFFFFF } else { 0 });
            let l = match crate::tastatur::layout() {
                crate::tastatur::Layout::Ch => t("Keyboard layout: Swiss German (CH)", "Tastaturlayout: Schweizerdeutsch (CH)"),
                crate::tastatur::Layout::Us => t("Keyboard layout: US", "Tastaturlayout: US"),
            };
            knopf(LAYOUT, 20, 126, 420, 48, 0xD8D8D8, l, 0);
            text(20, 190, t("Touchpad mode: finger moves a pointer, tap = click.", "Touchpad-Modus: Finger bewegt einen Zeiger, Tippen = Klick."), 0x505050);
        }
        Seite::Hintergrund => {
            let akt = konfig::hintergrund();
            for (i, (en, de, oben, unten)) in VERLAEUFE.iter().enumerate() {
                let x = 8 + i as i32 * 154;
                let gewaehlt = akt == Hintergrund::Verlauf(i);
                sys::knopf((x as u32) << 16 | 145, 60 << 16 | 99, (VERLAUF + i as u32) | 0x4000_0000, 0);
                if gewaehlt {
                    sys::rechteck(((x - 3) as u32) << 16 | 152, 57 << 16 | 106, BLAU);
                }
                for y in 0..70 {
                    let tt = y as u32 * 255 / 70;
                    let m = |s: u32| ((oben >> s & 255) * (255 - tt) + (unten >> s & 255) * tt) / 255;
                    sys::rechteck((x as u32) << 16 | 146, ((60 + y) as u32) << 16 | 1, m(16) << 16 | m(8) << 8 | m(0));
                }
                sys::rechteck((x as u32) << 16 | 146, 130 << 16 | 30, 0xFFFFFF);
                let n = t(en, de);
                text(x + (146 - 8 * n.chars().count() as i32) / 2, 137, n, 0x202020);
            }
            knopf(BILD, 8, 176, 300, 48, 0xD8D8D8, t("Image from file...", "Bild aus Datei..."), 0);
            if let Hintergrund::Bild(p) = &akt {
                let n: String = p.chars().rev().take(36).collect::<Vec<_>>().into_iter().rev().collect();
                text(320, 192, &n, BLAU);
            }
        }
        Seite::Speicher => {
            for (i, (pfad, en, de)) in [("/sd0/1", "SD card", "SD-Karte"), ("/rd/1", "Internal", "Intern")].iter().enumerate() {
                let y = 56 + i as i32 * 46;
                text(20, y, t(en, de), 0x202020);
                match kern::datei::speicherplatz(pfad) {
                    Some((ges, frei)) if ges > 0 => {
                        let belegt = ges.saturating_sub(frei);
                        let bw = (500 * belegt / ges) as u32;
                        sys::rechteck(20 << 16 | 500, ((y + 20) as u32) << 16 | 16, 0xC8E0C8);
                        sys::rechteck(20 << 16 | bw.max(1), ((y + 20) as u32) << 16 | 16, BLAU);
                        let s = format!("{} {} {}", mb(frei), t("free of", "frei von"), mb(ges));
                        text(520 - 8 * s.chars().count() as i32, y, &s, 0x404040);
                    }
                    _ => text(20, y + 20, t("not available", "nicht verfügbar"), 0x808080),
                }
            }
            // Z78: Sicherung auf die SD-Karte
            text(20, 154, t("Backup on the SD card (settings, appointments, bookmarks, saved games)", "Sicherung auf der SD-Karte (Einstellungen, Termine, Spielstände)"), 0x202020);
            let i = crate::sicherung::info();
            let s = match &i {
                Some(i) => {
                    let n = if i.dateien == 1 { t("file", "Datei") } else { t("files", "Dateien") };
                    format!("{} {}, {} {n}, {}", t("Last:", "Letzte:"), crate::sicherung::zeit_text(i), i.dateien, mb(i.bytes.max(1024)))
                }
                None => t("No backup yet. Wi-Fi password and PIN are not included.", "Noch keine Sicherung. WLAN-Passwort und PIN sind nie dabei.").to_string(),
            };
            text(20, 174, &s, 0x606060);
            let k = |id: u32, farbe: u32, s: &str, tf: u32| {
                let (x, y, w, h) = sicherung_knopf_lage(id);
                knopf(id, x, y, w, h, farbe, s, tf);
            };
            k(SICHERN, 0xD8D8D8, t("Back up now", "Jetzt sichern"), 0);
            if z.zurueck_frage {
                k(ZURUECKHOLEN, 0xB03030, t("Tap again to restore", "Nochmals tippen"), 0xFFFFFF);
            } else if i.is_some() {
                k(ZURUECKHOLEN, 0xD8D8D8, t("Restore...", "Zurückholen..."), 0);
            } else {
                k(ZURUECKHOLEN, 0xE8E8E8, t("Restore...", "Zurückholen..."), 0x909090);
            }
            let an = crate::sicherung::AUTOMATISCH.load(Relaxed);
            k(AUTO_SICHERN, if an { BLAU } else { 0xD8D8D8 }, if an { t("Automatic: on", "Automatisch: an") } else { t("Automatic: off", "Automatisch: aus") }, if an { 0xFFFFFF } else { 0 });
        }
        Seite::Energie => {
            // Z67: Zeiten wie bei Windows – erst sperren, später Licht aus
            // bzw. Always-on, dann Ruhezustand (alles ohne Berührung)
            let m = crate::sperre::MODUS.load(Relaxed);
            let sperre = m & crate::sperre::SPERRE_AN != 0;
            let aod = sperre && m & crate::sperre::ALWAYS_ON != 0;
            let pin = crate::sperre::PIN.load(Relaxed) != 0;
            let k = |id: u32, an: bool, s: &str| {
                let (x, y, w, h) = energie_knopf_lage(id);
                knopf(id, x, y, w, h, if an { BLAU } else { 0xD8D8D8 }, s, if an { 0xFFFFFF } else { 0 });
            };
            text(14, 70, t("Lock after:", "Sperren nach:"), 0x202020);
            let nach = crate::sperre::SPERREN_NACH.load(Relaxed);
            for (i, s) in konfig::SPERREN_WAHL.iter().enumerate() {
                let an = if *s == 0 { !sperre } else { sperre && nach == *s };
                k(SPERREN + i as u32, an, &if *s == 0 { t("Off", "Aus").to_string() } else { dauer(*s) });
            }
            text(14, 116, if aod { t("Always-on after:", "Always-on nach:") } else { t("Screen off after:", "Licht aus nach:") }, 0x202020);
            let aus = konfig::BILDSCHIRM_AUS.load(Relaxed);
            for (i, s) in konfig::AUS_WAHL.iter().enumerate() {
                k(AUS + i as u32, aus == *s, &dauer(*s));
            }
            text(14, 162, t("Sleep after:", "Ruhezustand nach:"), 0x202020);
            let ruhe = konfig::RUHE_NACH.load(Relaxed);
            for (i, s) in konfig::RUHE_WAHL.iter().enumerate() {
                if aod {
                    // mit Always-on gibt es keinen Ruhezustand: blass
                    let (x, y, w, h) = energie_knopf_lage(RUHE + i as u32);
                    knopf(RUHE + i as u32, x, y, w, h, if ruhe == *s { 0xB8C8E0 } else { 0xE8E8E8 }, &dauer(*s), 0x909090);
                } else {
                    k(RUHE + i as u32, ruhe == *s, &dauer(*s));
                }
            }
            let fotos = aod && m & crate::sperre::FOTOS != 0;
            k(ALWAYS_ON, aod, if fotos { t("Always-on: photos", "Always-on: Fotos") } else if aod { t("Always-on: clock", "Always-on: Uhr") } else { t("Always-on: off", "Always-on: aus") });
            k(PIN, pin, if pin { t("PIN: on (remove)", "PIN: an (entfernen)") } else { t("PIN: set ...", "PIN: festlegen ...") });
            k(JETZT_SPERREN, false, t("Lock now", "Jetzt sperren"));
        }
        Seite::Wlan => crate::wlan::zeichnen(&z.wlan, 6, 58, WLAN_ZEILEN, WLAN),
        // Q2: keine eigene Seite – die Kachel startet die Ortssuche der
        // Wetter-App (die Seite bleibt die Startseite)
        Seite::Wetter => {}
        Seite::System => {
            text(20, 64, &format!("{} {}", crate::shell::NAME, crate::shell::VERSION), 0x202020);
            text(20, 88, t("Updates come from the GitHub release (HTTPS, checksum checked).", "Updates kommen vom GitHub-Release (HTTPS, Prüfsumme geprüft)."), 0x606060);
            let geht = kern::aktualisierung::vorhanden();
            knopf(UPDATE_SUCHEN, 20, 116, 300, 48, if geht { 0xD8D8D8 } else { 0xE8E8E8 }, t("Check for updates", "Nach Updates suchen"), if geht { 0 } else { 0x909090 });
            if let Some(f) = &z.update {
                let b = format!("{} {}", t("Install", "Installieren:"), f.version);
                knopf(UPDATE_INSTALLIEREN, 330, 116, 290, 48, BLAU, &b, 0xFFFFFF);
            }
            if !geht {
                text(20, 176, t("Updates need Wi-Fi.", "Updates brauchen WLAN."), 0x808080);
            }
            text(20, 200, &z.update_text, 0x1A3A6A);
        }
        Seite::Sprache => {
            let s = kern::sprache::aktuell();
            for (i, (name, sp)) in [("English", Sprache::Englisch), ("Deutsch", Sprache::Deutsch)].iter().enumerate() {
                let an = s == *sp;
                knopf(SPRACHE + i as u32, 20 + i as i32 * 220, 70, 200, 48, if an { BLAU } else { 0xD8D8D8 }, name, if an { 0xFFFFFF } else { 0 });
            }
        }
    }
    let (meldung, farbe) = if z.seite == Seite::Wlan && z.meldung.is_empty() { (&z.wlan.meldung, crate::wlan::meldung_farbe(&z.wlan)) } else { (&z.meldung, if z.meldung_gut { 0x1A5A9A } else { 0xB03030 }) };
    if !meldung.is_empty() {
        text(8, h - 20, meldung, farbe);
    }
    sys::neuzeichnen(2);
}

/// Zwischenstand der WLAN-Liste zeichnen (Suchen, Verbinden).
fn wlan_neu(z: &mut Zustand, l: &crate::wlan::Liste) {
    let alt = core::mem::replace(
        &mut z.wlan,
        crate::wlan::Liste { netze: l.netze.clone(), erste: l.erste, meldung: l.meldung.clone(), meldung_ok: l.meldung_ok, gesucht: l.gesucht },
    );
    zeichnen(z);
    z.wlan = alt;
}

/// Z78: Meldung nach dem Zurückholen.
pub(crate) fn zurueck_text(gescheitert: usize) -> String {
    match gescheitert {
        0 => t("Restored - restarting...", "Zurückgeholt - Neustart...").to_string(),
        n => format!("{} {n} - {}", t("Restored, files failed:", "Zurückgeholt, Dateien gescheitert:"), t("restarting...", "Neustart...")),
    }
}

fn gespeichert(ok: bool) -> String {
    if ok { String::new() } else { t("Could not save the setting", "Einstellung nicht gespeichert").to_string() }
}

/// Programm „einstellungen“ (Parameter: Seite, z. B. „language“).
pub fn programm() {
    let start = match kern::argumente().as_str() {
        "display" => Seite::Anzeige,
        "sound" => Seite::Ton,
        "battery" => Seite::Akku,
        "time" => Seite::Zeit,
        "touch" => Seite::Touch,
        "wallpaper" => Seite::Hintergrund,
        "storage" => Seite::Speicher,
        "language" => Seite::Sprache,
        "power" => Seite::Energie,
        "wifi" => Seite::Wlan,
        "system" => Seite::System,
        _ => Seite::Start,
    };
    let symbole = KACHELN.iter().map(|k| symbol(k.3, 48)).collect();
    let mut z = Zustand {
        symbole,
        seite: start,
        zeit: ortszeit_felder(),
        meldung: String::new(),
        wlan: Default::default(),
        update: None,
        update_text: String::new(),
        zurueck_frage: false,
        meldung_gut: false,
    };
    sys::maske(0x07);
    let mut wlan_zustand = kern::wlan::zustand();
    loop {
        // WLAN: erstes Öffnen sucht Netze
        if z.seite == Seite::Wlan && !z.wlan.gesucht && kern::wlan::vorhanden() {
            zeichnen(&z);
            let mut wl = core::mem::take(&mut z.wlan);
            crate::wlan::suchen(&mut wl, &mut |l| wlan_neu(&mut z, l));
            z.wlan = wl;
            zeichnen(&z);
        }
        // Datum/Zeit-Seite: „Jetzt“ jede Sekunde aktuell halten; WLAN-Seite:
        // Zustand (Verbindung, Signal) alle 0,5 s prüfen
        let e = match z.seite {
            Seite::Zeit => sys::warte_ereignis_max(100),
            Seite::Wlan => sys::warte_ereignis_max(50),
            _ => sys::warte_ereignis(),
        };
        match e {
            0 if z.seite == Seite::Wlan => {
                let neu = kern::wlan::zustand();
                if neu != wlan_zustand {
                    wlan_zustand = neu;
                    zeichnen(&z);
                }
            }
            0 => zeichnen(&z),
            1 => zeichnen(&z),
            3 => {
                let id = sys::knopf_id() >> 8;
                z.meldung.clear();
                let frage = core::mem::take(&mut z.zurueck_frage);
                z.meldung_gut = false;
                match id {
                    1 => sys::ende(),
                    ZURUECK => z.seite = Seite::Start,
                    id if (KACHEL..KACHEL + KACHELN.len() as u32).contains(&id) => {
                        z.seite = KACHELN[(id - KACHEL) as usize].0;
                        if z.seite == Seite::Wetter {
                            // Ortssuche der Wetter-App (Touch, Bildschirmtastatur)
                            z.seite = Seite::Start;
                            let r = kern::datei::starten("/sys/wetter", "ort");
                            if r <= 0 {
                                // Start gescheitert (z. B. Speicher): sichtbar melden (Q1 Fund 1)
                                z.meldung = crate::dateimanager::startfehler(t("Weather", "Wetter"), r);
                            }
                        }
                        if z.seite == Seite::Zeit {
                            z.zeit = ortszeit_felder();
                        }
                    }
                    MINUS | PLUS => {
                        let d: i16 = if id == PLUS { 1 } else { -1 };
                        match z.seite {
                            Seite::Anzeige => {
                                let v = (i16::from(konfig::HELLIGKEIT.load(Relaxed)) + d).clamp(1, 10) as u8;
                                z.meldung = gespeichert(konfig::helligkeit_setzen(v));
                            }
                            Seite::Ton => {
                                let v = (i16::from(konfig::LAUTSTAERKE.load(Relaxed)) + d).clamp(0, 10) as u8;
                                z.meldung = gespeichert(konfig::lautstaerke_setzen(v));
                            }
                            _ => {}
                        }
                    }
                    id if (FELD_PLUS..FELD_PLUS + FELDER as u32).contains(&id) => feld_aendern(&mut z.zeit, (id - FELD_PLUS) as usize, 1),
                    id if (FELD_MINUS..FELD_MINUS + FELDER as u32).contains(&id) => feld_aendern(&mut z.zeit, (id - FELD_MINUS) as usize, -1),
                    UEBERNEHMEN => {
                        // Die Taskleiste zeigt die neue Zeit beim nächsten Takt (0,5 s)
                        let ok = konfig::uhr_setzen(felder_zu_utc(&z.zeit));
                        z.meldung = gespeichert(ok);
                    }
                    NTP => z.meldung = gespeichert(konfig::ntp_setzen(!kern::zeit::ntp_an())),
                    DREHEN => z.meldung = gespeichert(konfig::gedreht_setzen(!konfig::GEDREHT.load(Relaxed))),
                    DUNKEL => z.meldung = gespeichert(konfig::dunkel_setzen(!kern::dunkel::AN.load(Relaxed))),
                    id if (SPERREN..SPERREN + konfig::SPERREN_WAHL.len() as u32).contains(&id) => {
                        z.meldung = gespeichert(konfig::sperren_nach_setzen(konfig::SPERREN_WAHL[(id - SPERREN) as usize]));
                    }
                    JETZT_SPERREN => crate::sperre::sperren(),
                    ALWAYS_ON => {
                        // Always-on gilt nur mit Sperrbildschirm: schaltet ihn mit ein;
                        // Z79: aus → Uhr → Fotos → aus
                        use crate::sperre::{ALWAYS_ON as AOD, FOTOS, SPERRE_AN};
                        let m = crate::sperre::MODUS.load(Relaxed);
                        let neu = if m & AOD == 0 || m & SPERRE_AN == 0 {
                            (m | AOD | SPERRE_AN) & !FOTOS
                        } else if m & FOTOS == 0 {
                            m | FOTOS
                        } else {
                            m & !(AOD | FOTOS)
                        };
                        z.meldung = gespeichert(konfig::sperre_setzen(neu));
                        if neu & FOTOS != 0 && z.meldung.is_empty() && crate::fotorahmen::bilder().is_empty() {
                            z.meldung = t("No pictures yet: put them into ESP32-OS/Fotos on the SD card", "Noch keine Bilder: auf der SD-Karte in ESP32-OS/Fotos ablegen").to_string();
                        }
                    }
                    PIN if crate::sperre::PIN.load(Relaxed) != 0 => z.meldung = gespeichert(konfig::pin_setzen(None)),
                    PIN => {
                        if let Some(p) = crate::dateimanager::name_dialog(t("New PIN (4-8 digits)", "Neue PIN (4-8 Ziffern)"), "") {
                            let p = p.trim().to_string();
                            z.meldung = if !crate::sperre::pin_gueltig(&p) {
                                t("PIN: 4 to 8 digits", "PIN: 4 bis 8 Ziffern").to_string()
                            } else if crate::dateimanager::name_dialog(t("Repeat PIN", "PIN wiederholen"), "").is_some_and(|q| q.trim() == p) {
                                // PIN ohne Sperrbildschirm wäre wirkungslos: mit einschalten
                                let m = crate::sperre::MODUS.load(Relaxed);
                                let ok = konfig::pin_setzen(Some(&p)) && konfig::sperre_setzen(m | crate::sperre::SPERRE_AN);
                                gespeichert(ok)
                            } else {
                                t("PINs differ - not set", "PINs verschieden - nicht gesetzt").to_string()
                            };
                        }
                    }
                    id if (WIDGET..WIDGET + crate::widgets::ALLE.len() as u32).contains(&id) => {
                        let b = crate::widgets::ALLE[(id - WIDGET) as usize].bit();
                        z.meldung = gespeichert(konfig::widgets_setzen(crate::widgets::AN.load(Relaxed) ^ b));
                    }
                    TOUCHPAD => z.meldung = gespeichert(konfig::touchpad_setzen(!sys::eingabe::touchpad())),
                    LAYOUT => {
                        let neu = match crate::tastatur::layout() {
                            crate::tastatur::Layout::Ch => crate::tastatur::Layout::Us,
                            crate::tastatur::Layout::Us => crate::tastatur::Layout::Ch,
                        };
                        z.meldung = gespeichert(konfig::layout_setzen(neu));
                    }
                    id if (VERLAUF..VERLAUF + VERLAEUFE.len() as u32).contains(&id) => {
                        z.meldung = gespeichert(konfig::hintergrund_setzen(Hintergrund::Verlauf((id - VERLAUF) as usize)));
                    }
                    BILD => {
                        let start = if kern::datei::speicherplatz("/sd0/1").is_some() { "/sd0/1" } else { "/rd/1" };
                        if let Some(p) = kolibri::dialog::datei_dialog(kolibri::dialog::Modus::Oeffnen, start, "", (420, 300), (100, 10)) {
                            let (sw, sh) = crate::shell::bildschirm();
                            z.meldung = match crate::bildbetrachter::laden(&p) {
                                Ok(v) if konfig::hintergrund_vorbereiten(&v[0], sw as u32, sh as u32) => gespeichert(konfig::hintergrund_setzen(Hintergrund::Bild(p))),
                                Ok(_) => gespeichert(false),
                                Err(f) => f,
                            };
                        }
                    }
                    id if (AUS..AUS + konfig::AUS_WAHL.len() as u32).contains(&id) => {
                        z.meldung = gespeichert(konfig::bildschirm_aus_setzen(konfig::AUS_WAHL[(id - AUS) as usize]));
                    }
                    id if (RUHE..RUHE + konfig::RUHE_WAHL.len() as u32).contains(&id) => {
                        z.meldung = gespeichert(konfig::ruhe_nach_setzen(konfig::RUHE_WAHL[(id - RUHE) as usize]));
                    }
                    id if z.seite == Seite::Wlan && id >= WLAN => {
                        let mut wl = core::mem::take(&mut z.wlan);
                        crate::wlan::knopf_behandeln(&mut wl, id, WLAN, WLAN_ZEILEN, &mut |l| wlan_neu(&mut z, l));
                        z.wlan = wl;
                    }
                    UPDATE_SUCHEN if kern::aktualisierung::vorhanden() => {
                        z.update = None;
                        z.update_text = t("Checking for updates...", "Suche nach Updates...").to_string();
                        zeichnen(&z);
                        z.update_text = match kern::aktualisierung::pruefen(crate::shell::VERSION) {
                            Ok(Some(f)) => {
                                let s = format!("{} {}", t("New version available:", "Neue Version verfügbar:"), f.version);
                                z.update = Some(f);
                                s
                            }
                            Ok(None) => t("ESP32-OS is up to date.", "ESP32-OS ist aktuell.").to_string(),
                            Err(e) => e,
                        };
                        sys::debug_text(&format!("Update: {}\n", z.update_text));
                    }
                    UPDATE_INSTALLIEREN => {
                        if let Some(f) = z.update.clone() {
                            let laden = t("Downloading", "Lade");
                            let r = kern::aktualisierung::installieren(&f, &mut |p| {
                                z.update_text = format!("{laden} {} ... {p} %", f.version);
                                zeichnen(&z);
                            });
                            let ok = r.is_ok();
                            z.update_text = match r {
                                Ok(()) => t("Installed - restarting...", "Installiert - Neustart...").to_string(),
                                Err(e) => e,
                            };
                            sys::debug_text(&format!("Update: {}\n", z.update_text));
                            zeichnen(&z);
                            if ok {
                                crate::shell::starten("@neustart");
                            }
                        }
                    }
                    // Z78: Sicherung auf die SD-Karte
                    SICHERN => {
                        z.meldung = t("Backing up...", "Sichere...").to_string();
                        z.meldung_gut = true;
                        zeichnen(&z);
                        let r = crate::sicherung::sichern();
                        z.meldung_gut = r.is_ok();
                        z.meldung = match r {
                            Ok((_, 0)) => t("Backup saved.", "Sicherung gespeichert.").to_string(),
                            Ok((_, n)) => format!("{} {n}", t("Backup saved. Files skipped (too large or too many):", "Gespeichert. Ausgelassen (zu gross oder zu viele):")),
                            Err(f) => f.text().to_string(),
                        };
                    }
                    ZURUECKHOLEN if !frage => {
                        if crate::sicherung::info().is_some() {
                            z.zurueck_frage = true;
                            z.meldung = t("Replaces the current settings and saved games, then restarts.", "Ersetzt Einstellungen und Spielstände und startet neu.").to_string();
                        } else {
                            z.meldung = crate::sicherung::Fehler::KeineSicherung.text().to_string();
                        }
                    }
                    ZURUECKHOLEN => {
                        z.meldung = t("Restoring...", "Hole zurück...").to_string();
                        z.meldung_gut = true;
                        zeichnen(&z);
                        match crate::sicherung::zurueckholen() {
                            Ok((_, gescheitert)) => {
                                z.meldung = zurueck_text(gescheitert);
                                zeichnen(&z);
                                crate::shell::starten("@neustart");
                            }
                            Err(f) => {
                                z.meldung = f.text().to_string();
                                z.meldung_gut = false;
                            }
                        }
                    }
                    AUTO_SICHERN => z.meldung = gespeichert(konfig::sicherung_automatisch_setzen(!crate::sicherung::AUTOMATISCH.load(Relaxed))),
                    SPRACHE => z.meldung = gespeichert(konfig::sprache_setzen(Sprache::Englisch)),
                    id if id == SPRACHE + 1 => z.meldung = gespeichert(konfig::sprache_setzen(Sprache::Deutsch)),
                    _ => {}
                }
                if !z.meldung.is_empty() {
                    sys::debug_text(&format!("Einstellungen: {}\n", z.meldung));
                }
                zeichnen(&z);
            }
            _ => {}
        }
    }
}
