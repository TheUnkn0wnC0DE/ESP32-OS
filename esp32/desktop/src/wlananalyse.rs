//! Z45: WLAN-Analyse – zeigt die Funknetze in der Umgebung, ohne selbst zu
//! senden (nur die Suche des Funkteils). Drei Reiter:
//!
//! - „Kanäle“: jedes Netz als Trapez über seinem Kanal (2,4 GHz, 20 MHz
//!   breit = ±2 Kanäle), Höhe = Signalstärke in dBm; darunter der Tipp für
//!   den ruhigsten der überlappungsfreien Kanäle 1, 6 und 11.
//! - „Liste“: Name, Kanal, Signal (dBm und Balken), Sicherheit, Wi-Fi 6;
//!   das verbundene Netz ist markiert. Mehr als sechs Netze: ▲/▼ blättern.
//! - „Verlauf“: Signal der sechs stärksten Netze über die letzten 40
//!   Suchen (z. B. um den besten Platz für das Gerät zu finden).
//!
//! Gesucht wird alle 5 s, solange „Auto“ an ist; der Knopf hält die Suche
//! an und startet sie wieder. Versteckte Netze und mehrere Zugangspunkte
//! mit demselben Namen zählen mit (sie belegen den Kanal auch).
//! Ist der Funkteil noch nicht bereit (gleich nach dem Start braucht der C6
//! einige Sekunden – am Board gesehen), wartet die App und versucht es bei
//! jeder Suche wieder.

use kern::sprache::t;
use kern::sys;
use kern::wlan::{self, Netz};
use std::collections::VecDeque;

// Fenster (Bildschirmkoordinaten) – Arbeitsbereich 610 × 253
pub const FX: i32 = 10;
pub const FY: i32 = 4;
pub const FW: i32 = 620;
pub const FH: i32 = 306;

/// Reiter (Arbeitsbereich x, y, w, h); der i-te liegt bei x + i·124
pub const REITER: (i32, i32, i32, i32) = (4, 4, 120, 34);
/// Auto-Suche an/aus
pub const AUTO: (i32, i32, i32, i32) = (456, 4, 150, 34);
/// Blättern in der Liste
pub const HOCH: (i32, i32, i32, i32) = (572, 66, 34, 74);
pub const RUNTER: (i32, i32, i32, i32) = (572, 146, 34, 74);

const K_REITER: u32 = 10;
const K_AUTO: u32 = 20;
const K_HOCH: u32 = 21;
const K_RUNTER: u32 = 22;

/// Abstand der Suchen (Hundertstel)
pub const ABSTAND: u32 = 500;
/// Länge des Verlaufs (Suchen) und höchstens so viele Netze darin
pub const VERLAUF_LAENGE: usize = 40;
const VERLAUF_NETZE: usize = 32;
/// Zeilen der Liste
pub const LISTE_ZEILEN: usize = 6;

// Diagramm (Kanäle und Verlauf)
const PX: i32 = 36;
const PY: i32 = 46;
const PW: i32 = 566;

const FARBEN: [u32; 12] = [0x3A7BD5, 0xD9534F, 0x2E9E6F, 0xE0A030, 0x8E44AD, 0x16A0A0, 0xC0507A, 0x6A7B2A, 0x1F3F8F, 0xE8742E, 0x7F8C8D, 0x00A86B];

static ZULETZT: crate::Textmerker = crate::Textmerker::neu();

/// Zustand für die Tests: „Netze N, Reiter R, Tipp K, Auto an|aus, Suchen S“.
pub fn zuletzt() -> String {
    ZULETZT.holen()
}

/// Belegung der Kanäle 1..=14 (Index = Kanal): jedes Netz belastet seinen
/// Kanal und die Nachbarn bis ±4 (22 MHz breit, 5 MHz Raster), nach
/// Abstand schwächer, mit seiner Stärke über −100 dBm.
pub fn kanal_last(netze: &[Netz]) -> [u32; 15] {
    let mut last = [0u32; 15];
    for n in netze {
        let k = n.kanal as i32;
        if !(1..=14).contains(&k) {
            continue;
        }
        let staerke = (n.rssi + 100).max(0) as u32;
        for (c, l) in last.iter_mut().enumerate().skip(1) {
            let d = (c as i32 - k).unsigned_abs();
            if d <= 4 {
                *l += staerke * (5 - d);
            }
        }
    }
    last
}

/// Ruhigster der überlappungsfreien Kanäle 1, 6, 11 (bei Gleichstand der
/// kleinere).
pub fn bester_kanal(netze: &[Netz]) -> u8 {
    let last = kanal_last(netze);
    [1u8, 6, 11].into_iter().min_by_key(|&k| last[k as usize]).unwrap_or(1)
}

/// Name zum Anzeigen (versteckte Netze ohne Namen).
pub fn anzeigename(n: &Netz) -> String {
    if n.ssid.is_empty() { t("(hidden)", "(versteckt)").to_string() } else { n.ssid.clone() }
}

/// Farbe je Netzname: in der Reihenfolge des ersten Funds (gleich in allen
/// Reitern und bleibt, solange das Programm läuft); `namen` wächst dabei.
pub fn farbe(namen: &mut Vec<String>, name: &str) -> u32 {
    let i = namen.iter().position(|s| s == name).unwrap_or_else(|| {
        namen.push(name.to_string());
        namen.len() - 1
    });
    FARBEN[i % FARBEN.len()]
}

/// Neue Suche in den Verlauf: je Name der stärkste Wert (oder None, wenn
/// nicht gefunden); neue Namen beginnen mit Lücken. Höchstens
/// [`VERLAUF_LAENGE`] Einträge je Netz und [`VERLAUF_NETZE`] Netze (wer am
/// längsten fehlt, fällt heraus).
pub fn verlauf_eintragen(verlauf: &mut Vec<(String, VecDeque<Option<i32>>)>, netze: &[Netz]) {
    let laenge = verlauf.first().map_or(0, |(_, v)| v.len());
    for n in netze {
        let name = anzeigename(n);
        if !verlauf.iter().any(|(s, _)| *s == name) {
            verlauf.push((name, std::iter::repeat_n(None, laenge).collect()));
        }
    }
    for (name, werte) in verlauf.iter_mut() {
        let wert = netze.iter().filter(|n| anzeigename(n) == *name).map(|n| n.rssi).max();
        werte.push_back(wert);
        while werte.len() > VERLAUF_LAENGE {
            werte.pop_front();
        }
    }
    // zu viele Netze: die mit dem ältesten letzten Fund zuerst entfernen
    while verlauf.len() > VERLAUF_NETZE {
        let alter = |w: &VecDeque<Option<i32>>| w.iter().rev().position(Option::is_some).unwrap_or(usize::MAX);
        let i = (0..verlauf.len()).max_by_key(|&i| alter(&verlauf[i].1)).unwrap_or(0);
        verlauf.remove(i);
    }
}

struct Analyse {
    netze: Vec<Netz>,
    verlauf: Vec<(String, VecDeque<Option<i32>>)>,
    reiter: u8,
    auto: bool,
    oben: usize,
    meldung: Option<String>,
    suchen: u32,
    /// Namen in der Reihenfolge des ersten Funds (für die Farben)
    namen: std::cell::RefCell<Vec<String>>,
}

impl Analyse {
    fn farbe(&self, name: &str) -> u32 {
        farbe(&mut self.namen.borrow_mut(), name)
    }
}

fn text(x: i32, y: i32, s: &str, farbe: u32, gross: bool) {
    let f = if gross { 0x3100_0000 } else { 0x3000_0000 };
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, f | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn knopf(id: u32, (x, y, w, h): (i32, i32, i32, i32), farbe: u32, beschriftung: &str, schrift: u32) {
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, farbe);
    let breite = beschriftung.chars().count() as i32 * 8;
    text(x + (w - breite) / 2, y + (h - 16) / 2, beschriftung, schrift, false);
}

fn rechteck(x: i32, y: i32, w: i32, h: i32, farbe: u32) {
    if w > 0 && h > 0 {
        sys::rechteck((x as u32) << 16 | w as u32, (y as u32) << 16 | h as u32, farbe);
    }
}

fn linie(x0: i32, y0: i32, x1: i32, y1: i32, farbe: u32) {
    sys::linie((x0 as u32) << 16 | x1 as u32 & 0xFFFF, (y0 as u32) << 16 | y1 as u32 & 0xFFFF, farbe);
}

/// Höhe im Diagramm für dBm (−100 unten, −30 oben).
fn y_dbm(r: i32, ph: i32) -> i32 {
    let r = r.clamp(-100, -30);
    PY + ph - (r + 100) * ph / 70
}

fn kuerzen(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n.saturating_sub(2)).chain("..".chars()).collect() }
}

/// Raster mit dBm-Beschriftung links.
fn raster(ph: i32) {
    rechteck(PX, PY, PW, ph, 0xFFFFFF);
    for r in (-90..=-40).step_by(10) {
        let y = y_dbm(r, ph);
        linie(PX, y, PX + PW - 1, y, 0xE2E6EC);
        text(2, y - 8, &r.to_string(), 0x7A8794, false);
    }
}

fn kanaele_zeichnen(a: &Analyse) {
    let ph = 166;
    raster(ph);
    // Kanal c (auch Bruchteile) → x; Platz von −1 bis 16
    let schritt = PW as f32 / 17.0;
    let x_kanal = |c: f32| PX + ((c + 1.0) * schritt) as i32;
    let tipp = bester_kanal(&a.netze);
    let hoechster = a.netze.iter().map(|n| n.kanal).max().unwrap_or(13).max(13);
    for c in 1..=hoechster {
        let s = c.to_string();
        let farbe = if c == tipp { 0x2E9E6F } else { 0x50606F };
        text(x_kanal(c as f32) - s.len() as i32 * 4, PY + ph + 2, &s, farbe, false);
    }
    let mut schilder: Vec<(i32, i32, i32)> = Vec::new();
    // schwache zuerst, damit starke oben liegen
    let mut reihe: Vec<&Netz> = a.netze.iter().filter(|n| (1..=14).contains(&n.kanal)).collect();
    reihe.sort_by_key(|n| n.rssi);
    for n in reihe {
        let name = anzeigename(n);
        let f = a.farbe(&name);
        let c = n.kanal as f32;
        let (y0, y1) = (PY + ph - 1, y_dbm(n.rssi, ph));
        let punkte = [(x_kanal(c - 2.0), y0), (x_kanal(c - 1.0), y1), (x_kanal(c + 1.0), y1), (x_kanal(c + 2.0), y0)];
        for w in punkte.windows(2) {
            let (a0, a1) = (w[0], w[1]);
            let (x0, x1) = (a0.0.clamp(PX, PX + PW - 1), a1.0.clamp(PX, PX + PW - 1));
            linie(x0, a0.1, x1, a1.1, f);
            linie(x0, a0.1 - 1, x1, a1.1 - 1, f);
        }
        // Namensschild über der Spitze, ohne andere zu überdecken
        let s = kuerzen(&name, 12);
        let w = s.chars().count() as i32 * 8;
        let x = (x_kanal(c) - w / 2).clamp(PX + 2, PX + PW - w - 2);
        let mut y = (y1 - 19).max(PY + 2);
        while schilder.iter().any(|&(sx, sy, sw)| x < sx + sw && sx < x + w && (y - sy).abs() < 16) && y + 16 < PY + ph - 16 {
            y += 16;
        }
        schilder.push((x, y, w));
        text(x, y, &s, f, false);
    }
}

fn liste_zeichnen(a: &Analyse) {
    let kopf = 0x50606F;
    text(8, 46, t("Network", "Netz"), kopf, false);
    text(250, 46, t("Ch.", "Kanal"), kopf, false);
    text(310, 46, "Signal", kopf, false);
    text(430, 46, t("Security", "Sicherheit"), kopf, false);
    let verbunden = wlan::verbunden_mit();
    let breite = if a.netze.len() > LISTE_ZEILEN { 562 } else { 602 };
    for (i, n) in a.netze.iter().skip(a.oben).take(LISTE_ZEILEN).enumerate() {
        let y = 66 + i as i32 * 26;
        let ist = verbunden.as_deref() == Some(n.ssid.as_str()) && !n.ssid.is_empty();
        rechteck(4, y, breite, 24, if ist { 0xDDEBFA } else { 0xFFFFFF });
        let name = anzeigename(n);
        rechteck(8, y + 6, 8, 12, a.farbe(&name));
        text(22, y + 4, &kuerzen(&format!("{}{name}", if ist { "* " } else { "" }), 27), if n.ssid.is_empty() { 0x7A8794 } else { 0x202020 }, false);
        text(258, y + 4, &n.kanal.to_string(), 0x202020, false);
        text(310, y + 4, &format!("{} dBm", n.rssi), 0x202020, false);
        let b = wlan::balken(n.rssi);
        for k in 0..4u8 {
            let h = 4 + k as i32 * 4;
            rechteck(386 + k as i32 * 7, y + 20 - h, 5, h, if k < b { 0x2E9E6F } else { 0xD0D6DE });
        }
        text(430, y + 4, n.sicherheit.name(), if n.sicherheit.unterstuetzt() { 0x202020 } else { 0xB03020 }, false);
        if n.ax {
            text(breite - 52, y + 4, "WiFi6", 0x3A7BD5, false);
        }
    }
    if a.netze.len() > LISTE_ZEILEN {
        knopf(K_HOCH, HOCH, 0xD8DDE4, "^", 0x202020);
        knopf(K_RUNTER, RUNTER, 0xD8DDE4, "v", 0x202020);
    }
}

/// Die stärksten Netze der letzten Suche (für Verlauf und Legende).
fn staerkste(a: &Analyse, n: usize) -> Vec<String> {
    let mut namen: Vec<String> = Vec::new();
    for x in &a.netze {
        let s = anzeigename(x);
        if !namen.contains(&s) {
            namen.push(s);
        }
    }
    namen.truncate(n);
    namen
}

fn verlauf_zeichnen(a: &Analyse) {
    let ph = 140;
    raster(ph);
    let namen = staerkste(a, 6);
    for (k, name) in namen.iter().enumerate() {
        let f = a.farbe(name);
        if let Some((_, werte)) = a.verlauf.iter().find(|(s, _)| s == name) {
            // neuester Wert rechts
            let versatz = VERLAUF_LAENGE - werte.len();
            let x_i = |i: usize| PX + ((versatz + i) as i32 * (PW - 1)) / (VERLAUF_LAENGE as i32 - 1);
            let mut vorher: Option<(i32, i32)> = None;
            for (i, w) in werte.iter().enumerate() {
                match w {
                    Some(r) => {
                        let p = (x_i(i), y_dbm(*r, ph));
                        if let Some(v) = vorher {
                            linie(v.0, v.1, p.0, p.1, f);
                            linie(v.0, v.1 - 1, p.0, p.1 - 1, f);
                        } else {
                            rechteck(p.0 - 1, p.1 - 2, 3, 3, f);
                        }
                        vorher = Some(p);
                    }
                    None => vorher = None,
                }
            }
        }
        // Legende: drei Spalten, zwei Zeilen
        let (lx, ly) = (8 + (k as i32 % 3) * 200, PY + ph + 6 + (k as i32 / 3) * 20);
        rechteck(lx, ly + 3, 12, 10, f);
        text(lx + 18, ly, &kuerzen(name, 21), 0x202020, false);
    }
    let alt = format!("{} s", ABSTAND as usize / 100 * (VERLAUF_LAENGE - 1));
    text(PX + 2, PY + 2, &format!("-{alt}"), 0x9AA4B0, false);
    text(PX + PW - 6 * 8 - 2, PY + 2, t("now", "jetzt"), 0x9AA4B0, false);
}

fn zustand_zeichnen(a: &Analyse) {
    rechteck(0, 232, FW - 10, 20, 0xE8EAEE);
    let s = match &a.meldung {
        Some(m) => m.clone(),
        None => {
            let verbunden = wlan::verbunden_mit().map(|s| format!(" · {} {s}", t("connected:", "verbunden:"))).unwrap_or_default();
            format!("{} {} · {} {}{verbunden}", a.netze.len(), t("networks", "Netze"), t("best channel", "bester Kanal"), bester_kanal(&a.netze))
        }
    };
    text(6, 234, &kuerzen(&s, 75), if a.meldung.is_some() { 0xB03020 } else { 0x405060 }, false);
    ZULETZT.setzen(&format!(
        "Netze {}, Reiter {}, Tipp {}, Auto {}, Suchen {}, oben {}",
        a.netze.len(),
        a.reiter,
        bester_kanal(&a.netze),
        if a.auto { "an" } else { "aus" },
        a.suchen,
        a.oben
    ));
}

fn zeichnen(a: &Analyse) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xE8EAEE, 0, Some(t("Wi-Fi Analyzer", "WLAN-Analyse")));
    let namen = [t("Channels", "Kanäle"), t("List", "Liste"), t("History", "Verlauf")];
    for (i, n) in namen.iter().enumerate() {
        let (x, y, w, h) = REITER;
        let an = a.reiter as usize == i;
        knopf(K_REITER + i as u32, (x + i as i32 * 124, y, w, h), if an { 0x3A7BD5 } else { 0xD8DDE4 }, n, if an { 0xFFFFFF } else { 0x202020 });
    }
    let auto = if a.auto { t("Auto scan: on", "Auto-Suche: an") } else { t("Paused - scan", "Pause - suchen") };
    knopf(K_AUTO, AUTO, if a.auto { 0x2E9E6F } else { 0xD8DDE4 }, auto, if a.auto { 0xFFFFFF } else { 0x202020 });
    match a.reiter {
        0 => kanaele_zeichnen(a),
        1 => liste_zeichnen(a),
        _ => verlauf_zeichnen(a),
    }
    zustand_zeichnen(a);
    sys::neuzeichnen(2);
}

fn suchen(a: &mut Analyse) {
    if !wlan::vorhanden() {
        a.meldung = Some(t("Waiting for the Wi-Fi chip ...", "Warte auf den WLAN-Chip ...").into());
        return;
    }
    a.meldung = Some(t("Scanning ...", "Suche ...").into());
    zustand_zeichnen(a);
    match wlan::suchen_alle() {
        Ok(mut n) => {
            n.sort_by(|x, y| y.rssi.cmp(&x.rssi));
            verlauf_eintragen(&mut a.verlauf, &n);
            for x in &n {
                a.farbe(&anzeigename(x));
            }
            a.netze = n;
            a.oben = a.oben.min(a.netze.len().saturating_sub(LISTE_ZEILEN));
            a.meldung = None;
            a.suchen += 1;
            sys::debug_text(&format!("WLAN-Analyse: {} Netze, bester Kanal {}", a.netze.len(), bester_kanal(&a.netze)));
        }
        Err(e) => a.meldung = Some(format!("{} ({e})", t("Scan failed", "Suche fehlgeschlagen"))),
    }
}

/// Programm „wlananalyse“.
pub fn programm() {
    let mut a = Analyse { netze: Vec::new(), verlauf: Vec::new(), reiter: 0, auto: true, oben: 0, meldung: None, suchen: 0, namen: Default::default() };
    zeichnen(&a);
    suchen(&mut a);
    zeichnen(&a);
    let mut naechste = sys::zeitzaehler().wrapping_add(ABSTAND);
    loop {
        // Frist schon vorbei (Differenz „negativ“): gleich suchen (Review Z51)
        let rest = naechste.wrapping_sub(sys::zeitzaehler());
        let warten = if rest > u32::MAX / 2 { 1 } else { rest.min(ABSTAND) };
        let ereignis = if a.auto { sys::warte_ereignis_max(warten.max(1)) } else { sys::warte_ereignis() };
        match ereignis {
            0 if a.auto => {
                suchen(&mut a);
                zeichnen(&a);
                naechste = sys::zeitzaehler().wrapping_add(ABSTAND);
            }
            1 => zeichnen(&a),
            2 => {
                while sys::taste() & 0xFF != 1 {}
            }
            3 => match sys::knopf_id() >> 8 {
                1 => return,
                K_AUTO => {
                    a.auto = !a.auto;
                    if a.auto {
                        suchen(&mut a);
                        naechste = sys::zeitzaehler().wrapping_add(ABSTAND);
                    }
                    zeichnen(&a);
                }
                K_HOCH => {
                    a.oben = a.oben.saturating_sub(LISTE_ZEILEN - 1);
                    zeichnen(&a);
                }
                K_RUNTER => {
                    a.oben = (a.oben + LISTE_ZEILEN - 1).min(a.netze.len().saturating_sub(LISTE_ZEILEN));
                    zeichnen(&a);
                }
                id if (K_REITER..K_REITER + 3).contains(&id) => {
                    a.reiter = (id - K_REITER) as u8;
                    zeichnen(&a);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kern::wlan::Sicherheit;

    fn n(ssid: &str, rssi: i32, kanal: u8) -> Netz {
        Netz { ssid: ssid.into(), rssi, kanal, sicherheit: Sicherheit::Wpa2, ax: false }
    }

    #[test]
    fn kanaele_und_tipp() {
        // viel auf 1 und 6, nichts auf 11 → 11
        let netze = [n("a", -40, 1), n("b", -50, 6), n("c", -60, 3)];
        assert_eq!(bester_kanal(&netze), 11);
        let last = kanal_last(&netze);
        assert_eq!(last[1], 60 * 5 + 40 * 3, "a voll, c (Abstand 2) mit 3/5");
        assert_eq!(last[11], 0);
        // 11 stark belegt, 1 nur schwach → 1
        assert_eq!(bester_kanal(&[n("x", -30, 11), n("y", -45, 6), n("z", -95, 1)]), 1);
        // leer → 1; Kanal 14 und Unsinn stören nicht
        assert_eq!(bester_kanal(&[]), 1);
        assert_eq!(kanal_last(&[n("j", -50, 14), n("q", -50, 0)])[14], 50 * 5);
    }

    #[test]
    fn verlauf() {
        let mut v = Vec::new();
        verlauf_eintragen(&mut v, &[n("a", -50, 1), n("a", -45, 6)]);
        verlauf_eintragen(&mut v, &[n("b", -70, 1)]);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].1, [Some(-45), None], "stärkster Punkt, dann fehlend");
        assert_eq!(v[1].1, [None, Some(-70)], "neu mit Lücke");
        for _ in 0..50 {
            verlauf_eintragen(&mut v, &[n("a", -50, 1)]);
        }
        assert_eq!(v[0].1.len(), VERLAUF_LAENGE);
        // zu viele Namen: wer am längsten fehlt, fällt heraus
        for i in 0..40 {
            verlauf_eintragen(&mut v, &[n(&format!("n{i}"), -60, 6), n("a", -50, 1)]);
        }
        assert!(v.len() <= VERLAUF_NETZE);
        assert!(v.iter().any(|(s, _)| s == "a"), "a bleibt (immer gefunden)");
        assert!(!v.iter().any(|(s, _)| s == "b"), "b fällt heraus");
        assert_eq!(anzeigename(&n("", -50, 1)).starts_with('('), true);
        let mut namen = Vec::new();
        let f: Vec<u32> = ["a", "b", "a", "c"].iter().map(|s| farbe(&mut namen, s)).collect();
        assert_eq!((f[0], f[2]), (FARBEN[0], FARBEN[0]), "gleicher Name, gleiche Farbe");
        assert_eq!((f[1], f[3]), (FARBEN[1], FARBEN[2]), "neue Namen der Reihe nach");
    }
}
