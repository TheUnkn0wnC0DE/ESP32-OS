//! Z50: Widgets auf dem Desktop – Kacheln rechts neben den Symbolen:
//! Uhr mit Datum, Wetter (letzter Abruf, alle 30 min neu), Akku und der
//! nächste Wecker. Gezeichnet in denselben Puffer wie der Desktop (ein
//! Aufruf, kein Flackern); `@icon` zeichnet sie neu, sobald sich ihr
//! [`Stand`] ändert (jede Minute die Uhr). Antippen öffnet das passende
//! Programm. Welche Kacheln sichtbar sind, steht in den Einstellungen
//! (Anzeige → Widgets).

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};
use kern::grafik::Zeichner;
use kern::sprache::t;
use std::sync::Mutex;

/// Breite der Kachelspalte.
pub const BREITE: i32 = 232;
/// Abstand zum Rand und zwischen den Kacheln.
pub const RAND: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kachel {
    Uhr,
    Wetter,
    Akku,
    Wecker,
}

pub const ALLE: [Kachel; 4] = [Kachel::Uhr, Kachel::Wetter, Kachel::Akku, Kachel::Wecker];

impl Kachel {
    pub fn bit(self) -> u8 {
        1 << ALLE.iter().position(|&k| k == self).unwrap_or(0)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kachel::Uhr => t("Clock", "Uhr"),
            Kachel::Wetter => t("Weather", "Wetter"),
            Kachel::Akku => t("Battery", "Akku"),
            Kachel::Wecker => t("Alarm", "Wecker"),
        }
    }

    /// Programm (und Argument), das ein Tipp auf die Kachel öffnet.
    pub fn programm(self) -> (&'static str, &'static str) {
        match self {
            Kachel::Uhr | Kachel::Wecker => ("uhr", ""),
            Kachel::Wetter => ("wetter", ""),
            Kachel::Akku => ("einstellungen", "battery"),
        }
    }

    fn hoehe(self) -> i32 {
        match self {
            Kachel::Uhr => 112,
            Kachel::Wetter => 84,
            Kachel::Akku => 56,
            Kachel::Wecker => 48,
        }
    }
}

/// Eingeschaltete Kacheln (Bits nach [`Kachel::bit`]); Standard: alle.
pub static AN: AtomicU8 = AtomicU8::new(0x0F);

/// Kurzform des letzten Wetterabrufs (für die Kachel und den Neustart).
#[derive(Clone, Debug, PartialEq)]
pub struct WetterKurz {
    pub temp: f64,
    pub code: u32,
    /// Uhrzeit der Messung („14:30“), falls bekannt.
    pub stand: String,
}

static WETTER: Mutex<Option<WetterKurz>> = Mutex::new(None);
/// Name des Wetter-Orts (`None` = keiner gewählt); `ORT_GELESEN` = schon
/// aus der Konfiguration geholt (nicht jede Sekunde die Datei lesen).
static ORT: Mutex<Option<String>> = Mutex::new(None);
static ORT_GELESEN: AtomicBool = AtomicBool::new(false);
static WETTER_GELESEN: AtomicBool = AtomicBool::new(false);
/// Unix-Sekunden des nächsten Wetterabrufs der Kachel (0 = sofort, wenn
/// WLAN da ist). 32 Bit: RISC-V-32 hat keine 64-Bit-Atomics.
static NAECHSTER_ABRUF: AtomicU32 = AtomicU32::new(0);

const SCHLUESSEL_WETTER: &str = "widget_weather";

/// Text für die Konfiguration („temp;code;stand“).
pub fn wetter_text(w: &WetterKurz) -> String {
    format!("{:.1};{};{}", w.temp, w.code, w.stand)
}

pub fn wetter_aus_text(s: &str) -> Option<WetterKurz> {
    let mut t = s.trim().splitn(3, ';');
    let temp = t.next()?.parse().ok()?;
    let code = t.next()?.parse().ok()?;
    let stand = t.next().unwrap_or("").chars().take(5).collect();
    Some(WetterKurz { temp, code, stand })
}

/// Neuer Wetterstand (aus der Wetter-App oder dem Abruf der Kachel):
/// merken und für den nächsten Start speichern.
pub fn wetter_merken(w: &crate::wetter::Wetter) {
    let k = WetterKurz { temp: w.temp, code: w.code, stand: w.stand.clone().unwrap_or_default() };
    crate::konfig::widget_speichern(SCHLUESSEL_WETTER, &wetter_text(&k));
    *WETTER.lock().unwrap_or_else(|e| e.into_inner()) = Some(k);
    WETTER_GELESEN.store(true, Relaxed);
}

/// Der Wetter-Ort hat sich geändert (Wetter-App): Name neu lesen, alter
/// Wetterstand gilt nicht mehr, gleich neu abrufen.
pub fn ort_geaendert() {
    ORT_GELESEN.store(false, Relaxed);
    *WETTER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    WETTER_GELESEN.store(true, Relaxed);
    NAECHSTER_ABRUF.store(0, Relaxed);
}

fn ort() -> Option<String> {
    if !ORT_GELESEN.swap(true, Relaxed) {
        *ORT.lock().unwrap_or_else(|e| e.into_inner()) = crate::konfig::wetter_ort().map(|o| o.name);
    }
    ORT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn wetter() -> Option<WetterKurz> {
    if !WETTER_GELESEN.swap(true, Relaxed) {
        let w = crate::konfig::widget_lesen(SCHLUESSEL_WETTER).and_then(|s| wetter_aus_text(&s));
        *WETTER.lock().unwrap_or_else(|e| e.into_inner()) = w;
    }
    WETTER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Alles, was die Kacheln zeigen – ändert er sich, zeichnet `@icon` neu.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stand {
    pub an: u8,
    /// Ortszeit auf die Minute (Sekunden seit 1970), `None` = Uhr nicht gestellt.
    pub minute: Option<i64>,
    pub ort: Option<String>,
    pub wetter: Option<WetterKurz>,
    pub akku: Option<u8>,
    /// Weckzeit (Minute des Tages), nur wenn der Wecker an ist.
    pub wecker: Option<u32>,
}

pub fn stand() -> Stand {
    let unix = kern::zeit::unix();
    let akku = crate::konfig::AKKU.load(Relaxed);
    let w = crate::konfig::WECKER.load(Relaxed);
    Stand {
        an: AN.load(Relaxed),
        minute: (unix >= crate::konfig::UHR_GUELTIG_AB).then(|| kern::zeit::lokal(unix).div_euclid(60) * 60),
        ort: ort(),
        wetter: wetter(),
        akku: (akku <= 100).then_some(akku),
        wecker: (w & 1 << 16 != 0).then_some(w & 0xFFFF),
    }
}

/// Sichtbare Kacheln mit Lage (y, Höhe) ab `y0`: Akku nur, wenn die
/// Firmware misst; Wecker nur, wenn er an ist. Was unten nicht mehr in
/// `hoehe` passt, fällt weg (eine kleinere Kachel danach darf nachrücken).
pub fn kacheln(s: &Stand, y0: i32, hoehe: i32) -> Vec<(Kachel, i32, i32)> {
    let mut v = Vec::new();
    let mut y = y0;
    for k in ALLE {
        let da = s.an & k.bit() != 0
            && match k {
                Kachel::Akku => s.akku.is_some(),
                Kachel::Wecker => s.wecker.is_some(),
                _ => true,
            };
        if da && y + k.hoehe() <= y0 + hoehe {
            v.push((k, y, k.hoehe()));
            y += k.hoehe() + RAND;
        }
    }
    v
}

/// Linker Rand der Kachelspalte, wenn sie rechts neben die Symbole passt
/// (`symbole_rechts` = rechter Rand der letzten Symbolspalte).
pub fn spalte_x(w: i32, symbole_rechts: i32) -> Option<i32> {
    let x = w - RAND - BREITE;
    (x >= symbole_rechts + RAND).then_some(x)
}

const WOCHENTAGE: [(&str, &str); 7] = [
    ("Sunday", "Sonntag"),
    ("Monday", "Montag"),
    ("Tuesday", "Dienstag"),
    ("Wednesday", "Mittwoch"),
    ("Thursday", "Donnerstag"),
    ("Friday", "Freitag"),
    ("Saturday", "Samstag"),
];

/// „Sonntag, 20. Dezember“ / „Sunday, December 20“.
pub fn datum_text(lokal: i64) -> String {
    let tage = lokal.div_euclid(86_400);
    let (_, m, d) = kern::zeit::datum_aus_tagen(tage);
    let (we, wd) = WOCHENTAGE[kern::zeit::wochentag(tage) as usize % 7];
    let (me, md) = crate::kalender::MONATE[(m as usize).clamp(1, 12) - 1];
    if kern::sprache::aktuell() == kern::sprache::Sprache::Deutsch { format!("{wd}, {d}. {md}") } else { format!("{we}, {me} {d}") }
}

fn text(z: &mut Zeichner, x: i32, y: i32, s: &str, farbe: u32, faktor: i32) {
    let zeichen = kern::schrift::zeichen(s.as_bytes(), kern::schrift::Kodierung::Utf8, false, s.chars().count());
    kern::schrift::zeichnen(&zeichen, kern::schrift::Kodierung::Utf8, faktor, x, y, &mut |rx, ry, rw, rh| z.rechteck(rx, ry, rw, rh, farbe), None);
}

fn breite(s: &str, faktor: i32) -> i32 {
    8 * faktor * s.chars().count() as i32
}

/// Text auf `max` Zeichen kürzen („..“ am Ende; „…“ fehlt in der Schrift).
fn kuerzen(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { s.chars().take(max.saturating_sub(2)).chain("..".chars()).collect() }
}

const HG: u32 = 0x18243A;
const RAHMEN: u32 = 0x3A5A8A;
const WEISS: u32 = 0xFFFFFF;
const GRAU: u32 = 0xB8C8E0;

/// Kacheln in `z` zeichnen; `x0` = linker Rand der Spalte, Lagen aus
/// [`kacheln`] (y absolut im Puffer, `dy` wird abgezogen – für das
/// Neuzeichnen nur der Spalte).
pub fn zeichnen(z: &mut Zeichner, x0: i32, dy: i32, s: &Stand, lagen: &[(Kachel, i32, i32)]) {
    for &(k, y, h) in lagen {
        let y = y - dy;
        z.rechteck(x0, y, BREITE, h, RAHMEN);
        z.rechteck(x0 + 1, y + 1, BREITE - 2, h - 2, HG);
        let innen = BREITE - 24;
        match k {
            Kachel::Uhr => match s.minute {
                Some(l) => {
                    let hm = format!("{:02}:{:02}", l.rem_euclid(86_400) / 3600, l.rem_euclid(3600) / 60);
                    text(z, x0 + (BREITE - breite(&hm, 4)) / 2, y + 10, &hm, WEISS, 4);
                    let d = kuerzen(&datum_text(l), (innen / 8) as usize);
                    text(z, x0 + (BREITE - breite(&d, 1)) / 2, y + 84, &d, GRAU, 1);
                }
                None => {
                    let a = "--:--";
                    text(z, x0 + (BREITE - breite(a, 4)) / 2, y + 10, a, GRAU, 4);
                    let d = t("Clock not set", "Uhr nicht gestellt");
                    text(z, x0 + (BREITE - breite(d, 1)) / 2, y + 84, d, GRAU, 1);
                }
            },
            Kachel::Wetter => match (&s.ort, &s.wetter) {
                (Some(o), Some(w)) => {
                    crate::wetter::symbol_mit(x0 + 12, y + 18, 48, w.code, &mut |rx, ry, rw, rh, c| z.rechteck(rx, ry, rw, rh, c));
                    let tt = format!("{}°", w.temp.round() as i64);
                    text(z, x0 + 72, y + 12, &tt, WEISS, 2);
                    text(z, x0 + 72, y + 46, &kuerzen(o, ((BREITE - 84) / 8) as usize), GRAU, 1);
                    if !w.stand.is_empty() {
                        text(z, x0 + 72, y + 64, &format!("{} {}", t("As of", "Stand"), w.stand), GRAU, 1);
                    }
                }
                (Some(o), None) => {
                    text(z, x0 + 12, y + 14, &kuerzen(o, (innen / 8) as usize), WEISS, 1);
                    text(z, x0 + 12, y + 40, t("No weather data yet", "Noch keine Wetterdaten"), GRAU, 1);
                    text(z, x0 + 12, y + 58, t("(needs Wi-Fi)", "(braucht WLAN)"), GRAU, 1);
                }
                (None, _) => {
                    text(z, x0 + 12, y + 14, t("Weather", "Wetter"), WEISS, 1);
                    text(z, x0 + 12, y + 40, t("Tap to choose a place", "Tippen: Ort wählen"), GRAU, 1);
                }
            },
            Kachel::Akku => {
                let p = s.akku.unwrap_or(0);
                // Symbol: Rahmen, Pol, Füllung (rot unter 20 %)
                z.rechteck(x0 + 12, y + 16, 44, 24, GRAU);
                z.rechteck(x0 + 14, y + 18, 40, 20, HG);
                z.rechteck(x0 + 56, y + 23, 4, 10, GRAU);
                let c = if p < 20 { 0xE04040 } else { 0x60D070 };
                z.rechteck(x0 + 16, y + 20, (36 * i32::from(p) / 100).max(1), 16, c);
                let pt = format!("{p} %");
                text(z, x0 + 72, y + 12, &pt, WEISS, 2);
            }
            Kachel::Wecker => {
                let m = s.wecker.unwrap_or(0);
                let a = format!("{} {:02}:{:02}", t("Alarm", "Wecker"), m / 60, m % 60);
                // Glocke: oben halbrund, unten breiter werdend, Klöppel
                for zeile in 0..18i32 {
                    let halb = if zeile < 8 { ((64 - (8 - zeile) * (8 - zeile)) as f64).sqrt() as i32 } else { 8 + (zeile - 8) / 3 };
                    z.rechteck(x0 + 28 - halb, y + 10 + zeile, 2 * halb + 1, 1, GRAU);
                }
                z.rechteck(x0 + 25, y + 30, 7, 4, GRAU);
                text(z, x0 + 52, y + 16, &a, WEISS, 1);
            }
        }
    }
}

/// Wetter für die Kachel holen, wenn fällig (alle 30 min, nach einem
/// Fehler nach 5 min), ein Ort gewählt und WLAN verbunden ist; true = neuer
/// Stand. Läuft in `@icon` (blockiert dort kurz, wie die Wetter-App).
pub fn wetter_holen_wenn_faellig() -> bool {
    if AN.load(Relaxed) & Kachel::Wetter.bit() == 0 || kern::wlan::verbunden_mit().is_none() {
        return false;
    }
    let jetzt = kern::zeit::unix().max(0) as u32;
    if jetzt < NAECHSTER_ABRUF.load(Relaxed) {
        return false;
    }
    let Some(o) = crate::konfig::wetter_ort() else {
        NAECHSTER_ABRUF.store(jetzt + 1800, Relaxed);
        return false;
    };
    let neu = match kern::abruf::text(&crate::wetter::wetter_url(&o)) {
        Ok((200, s)) => crate::wetter::wetter_lesen(&s),
        _ => None,
    };
    kern::sys::debug_text(&format!("Widget Wetter: {:?}", neu.as_ref().map(|w| (w.temp, w.code))));
    match neu {
        Some(w) => {
            wetter_merken(&w);
            NAECHSTER_ABRUF.store(jetzt + 1800, Relaxed);
            true
        }
        None => {
            NAECHSTER_ABRUF.store(jetzt + 300, Relaxed);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wetter_text_hin_und_zurueck() {
        let w = WetterKurz { temp: -3.4, code: 61, stand: "14:30".into() };
        assert_eq!(wetter_aus_text(&wetter_text(&w)), Some(WetterKurz { temp: -3.4, code: 61, stand: "14:30".into() }));
        assert_eq!(wetter_aus_text("x;1;"), None);
        assert_eq!(wetter_aus_text("5.0;3;").map(|w| w.stand), Some(String::new()));
    }

    #[test]
    fn kacheln_je_nach_stand() {
        let mut s = Stand { an: 0x0F, minute: Some(0), ort: None, wetter: None, akku: None, wecker: None };
        let k: Vec<Kachel> = kacheln(&s, 8, 400).iter().map(|k| k.0).collect();
        assert_eq!(k, [Kachel::Uhr, Kachel::Wetter], "ohne Akkumessung und Wecker");
        s.akku = Some(80);
        s.wecker = Some(7 * 60);
        let l = kacheln(&s, 8, 400);
        assert_eq!(l.iter().map(|k| k.0).collect::<Vec<_>>(), ALLE);
        assert_eq!(l[1].1, 8 + 112 + RAND);
        // zu wenig Höhe: was nicht mehr passt, fällt weg (kleinere rücken nach)
        assert_eq!(kacheln(&s, 8, 200).iter().map(|k| k.0).collect::<Vec<_>>(), [Kachel::Uhr, Kachel::Akku]);
        s.an = Kachel::Akku.bit();
        assert_eq!(kacheln(&s, 8, 400).iter().map(|k| k.0).collect::<Vec<_>>(), [Kachel::Akku]);
    }

    #[test]
    fn spalte_nur_mit_platz() {
        assert_eq!(spalte_x(800, 332), Some(800 - 8 - BREITE));
        assert_eq!(spalte_x(640, 548), None);
    }

    #[test]
    fn datum_deutsch_und_englisch() {
        // 2026-12-20 ist ein Sonntag
        let l = kern::zeit::tage_aus_datum(2026, 12, 20) * 86_400 + 3600;
        let d = datum_text(l);
        assert!(d == "Sunday, December 20" || d == "Sonntag, 20. Dezember", "{d}");
    }
}
