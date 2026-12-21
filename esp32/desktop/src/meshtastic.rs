//! Z47 (c): App „Meshtastic (Beta)“ – ESP32-OS als Meshtastic-Knoten mit
//! einem SX1262-Modul an der Stiftleiste (Waveshare, siehe
//! `docs/development/LORA.md`).
//!
//! Reiter „Chat“ (öffentlicher Kanal LongFast, eigene Nachrichten mit
//! „weitergeleitet“, sobald ein anderer Knoten sie weitergibt), „Knoten“
//! (Name, ID, Sprünge, SNR, zuletzt gehört) und „Info“ (eigener Name,
//! Funkeinstellungen, Sendezeit, Zähler). Der Funk läuft nur, solange das
//! Fenster offen ist; ohne Modul sagt die App, was fehlt.
//!
//! Beta: am PC gegen eine Nachbildung des Chips getestet, mit Funk erst,
//! wenn das Modul da ist.

use crate::mesh::{self, Mesh, Neu};
use crate::sx1262::{self, Ereignis, Fehler, Sx1262};
use kern::sprache::t;
use kern::sys;

pub const FX: i32 = 10;
pub const FY: i32 = 4;
pub const FW: i32 = 620;
pub const FH: i32 = 306;
pub const K_REITER: u32 = 10;
pub const K_SCHREIBEN: u32 = 20;
pub const K_HOCH: u32 = 21;
pub const K_RUNTER: u32 = 22;
pub const K_NAME: u32 = 23;
pub const K_NEU_VERSUCHEN: u32 = 24;
const LISTE_Y: i32 = 44;
const ZEILE_H: i32 = 38;
pub const ZEILEN: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reiter {
    Chat,
    Knoten,
    Info,
}

struct Zustand {
    mesh: Mesh,
    funk: Result<Sx1262, Fehler>,
    reiter: Reiter,
    /// Chat: so viele Nachrichten über der neuesten; Knoten: erste Zeile.
    oben: usize,
    meldung: Option<(String, u32)>,
    /// Länge des gerade gesendeten Pakets.
    sendet: Option<usize>,
}

static ZUSTAND: crate::Textmerker = crate::Textmerker::neu();
static MELDUNG: crate::Textmerker = crate::Textmerker::neu();

/// Für Tests: „Reiter Funk N<Nachrichten> K<Knoten> S<gesendet>
/// W<weitergeleitet> o<oben>“.
pub fn stand() -> String {
    ZUSTAND.holen()
}

/// Für Tests: angezeigte Meldung.
pub fn meldung() -> String {
    MELDUNG.holen()
}

/// Anschluss an der Stiftleiste (Leisten-Pins, siehe LORA.md).
pub const VERDRAHTUNG: &str = "NSS 16, MISO 20, SCK 22, MOSI 24, BUSY 12, DIO1 14, RESET 11, RF 17, 3V3 18, GND 19";

fn jetzt_ms() -> u64 {
    u64::from(sys::zeitzaehler()) * 10
}

fn unix() -> i64 {
    let u = kern::zeit::unix();
    if u >= crate::konfig::UHR_GUELTIG_AB { u } else { 0 }
}

/// Eigene Daten: (Nummer, langer Name, Kurzname). Die Nummer kommt beim
/// ersten Start aus der WLAN-MAC (wie bei Meshtastic) und bleibt dann.
fn eigene_daten() -> (u32, String, String) {
    if let Some(s) = crate::konfig::mesh() {
        let mut t = s.split(';');
        if let (Some(n), Some(l), Some(k)) = (t.next(), t.next(), t.next()) {
            if let Ok(n) = u32::from_str_radix(n, 16) {
                if n != 0 && n != mesh::RUNDRUF && !l.is_empty() && !k.is_empty() {
                    return (n, l.into(), k.into());
                }
            }
        }
    }
    let mac = kern::wlan::zustand().mac;
    let mut n = mesh::knoten_aus_mac(&mac);
    if n == 0 || n == mesh::RUNDRUF {
        n = zufall() | 0x1000_0000;
    }
    let kurz = format!("{:04x}", n & 0xFFFF);
    let lang = format!("ESP32-OS {kurz}");
    crate::konfig::mesh_setzen(&format!("{n:08x};{lang};{kurz}"));
    (n, lang, kurz)
}

fn zufall() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(sys::zeitzaehler());
    h.finish() as u32
}

fn text(x: i32, y: i32, s: &str, farbe: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn kuerzen(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut k: String = s.chars().take(n.saturating_sub(3)).collect();
        k.push_str("...");
        k
    }
}

/// Lage (Arbeitsbereich) der Knöpfe.
pub fn knopf_lage(id: u32) -> (i32, i32, i32, i32) {
    let unten = innen_h() - 40;
    match id {
        K_SCHREIBEN => (4, unten, 220, 36),
        K_NEU_VERSUCHEN => (232, unten, 160, 36),
        K_NAME => (FW - 10 - 180, LISTE_Y, 176, 34),
        K_HOCH => (FW - 10 - 38, LISTE_Y, 34, 90),
        K_RUNTER => (FW - 10 - 38, LISTE_Y + 98, 34, 90),
        id => (4 + (id - K_REITER) as i32 * 134, 4, 130, 34),
    }
}

/// Bildschirm-Mitte eines Knopfs (für Tests).
pub fn knopf_mitte(id: u32) -> (i32, i32) {
    let skin = kern::kern_abschnitt(|| kern::fenster::mit_welt(|w| w.skin.hoehe));
    let (x, y, w, h) = knopf_lage(id);
    (FX + 5 + x + w / 2, FY + skin + y + h / 2)
}

fn innen_h() -> i32 {
    FH - sys::stil(4, 0, 0, &mut []).0 as i32 - 5
}

fn knopf(id: u32, farbe: u32, s: &str, tf: u32) {
    let (x, y, w, h) = knopf_lage(id);
    crate::shell::knopf_mit_text(id, x, y, w, h, farbe, &kuerzen(s, ((w - 8) / 8) as usize), tf);
}

fn pfeile(hoch: bool, runter: bool) {
    for (id, an, oben) in [(K_HOCH, hoch, true), (K_RUNTER, runter, false)] {
        let (x, y, w, h) = knopf_lage(id);
        sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, if an { 0xD8DDE4 } else { 0xECEEF1 });
        let farbe = if an { 0x303A48 } else { 0xB0B6BE };
        let (mx, my) = (x + w / 2, y + h / 2);
        for i in 0..7 {
            let yy = if oben { my - 3 + i } else { my + 3 - i };
            sys::rechteck(((mx - i) as u32) << 16 | (2 * i + 1) as u32, (yy as u32) << 16 | 1, farbe);
        }
    }
}

/// Uhrzeit (lokal); leer, wenn die Uhr nicht gestellt ist.
fn zeit_text(unix: i64) -> String {
    if unix == 0 {
        return String::new();
    }
    let l = kern::zeit::lokal(unix).rem_euclid(86_400);
    format!("{:02}:{:02}", l / 3600, l / 60 % 60)
}

fn vor_text(ms: u64, jetzt: u64) -> String {
    let s = jetzt.saturating_sub(ms) / 1000;
    match s {
        0..=59 => t("just now", "gerade eben").into(),
        60..=3599 => format!("{} min", s / 60),
        _ => format!("{} h", s / 3600),
    }
}

fn funk_text(f: &Result<Sx1262, Fehler>) -> (String, u32) {
    match f {
        Ok(_) => (t("LoRa on: LongFast, EU 868", "LoRa an: LongFast, EU 868").into(), 0x1E7B45),
        Err(Fehler::KeinBus) => (t("No LoRa connection on this board (Waveshare only)", "Kein LoRa-Anschluss auf diesem Board (nur Waveshare)").into(), 0xB03030),
        Err(Fehler::KeinModul) => (t("No LoRa module found (SX1262 at the pin header)", "Kein LoRa-Modul gefunden (SX1262 an der Stiftleiste)").into(), 0xB03030),
        Err(Fehler::Haengt) => (t("LoRa module does not respond (BUSY)", "LoRa-Modul antwortet nicht (BUSY)").into(), 0xB03030),
    }
}

fn zeichnen(z: &Zustand) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xF4F5F7, 0, Some("Meshtastic (Beta)"));
    let jetzt = jetzt_ms();
    let reiter = [
        (Reiter::Chat, format!("Chat ({})", z.mesh.nachrichten.len())),
        (Reiter::Knoten, format!("{} ({})", t("Nodes", "Knoten"), z.mesh.knoten.len())),
        (Reiter::Info, "Info".to_string()),
    ];
    for (i, (r, s)) in reiter.iter().enumerate() {
        let an = *r == z.reiter;
        knopf(K_REITER + i as u32, if an { 0x3A7BD5 } else { 0xD8DDE4 }, s, if an { 0xFFFFFF } else { 0x202020 });
    }
    // Funkzustand oben rechts: grüner oder roter Punkt
    let an = z.funk.is_ok();
    let (px, py) = (4 + 3 * 134 + 8, 14);
    sys::rechteck((px as u32) << 16 | 12, (py as u32) << 16 | 12, if an { 0x2EAD5B } else { 0xD04040 });
    text(px + 18, 13, if an { "LoRa" } else { t("no LoRa", "kein LoRa") }, 0x404850);
    text(FW - 10 - 40, 13, "Beta", 0xC07000);
    let h = innen_h();
    match z.reiter {
        Reiter::Chat => {
            let n = z.mesh.nachrichten.len();
            let ende = n.saturating_sub(z.oben);
            let anfang = ende.saturating_sub(ZEILEN);
            if n == 0 {
                let (s, f) = match &z.funk {
                    Ok(_) => (t("No messages yet. Messages on the public channel appear here.", "Noch keine Nachrichten. Nachrichten im öffentlichen Kanal erscheinen hier.").to_string(), 0x505050),
                    Err(_) => funk_text(&z.funk),
                };
                let mut zeilen = crate::rss::umbrechen(&s, 70);
                if matches!(z.funk, Err(Fehler::KeinModul | Fehler::Haengt)) {
                    zeilen.push(String::new());
                    zeilen.push(t("Module: Waveshare Pico-LoRa-SX1262 (868 MHz). Pin header:", "Modul: Waveshare Pico-LoRa-SX1262 (868 MHz). Stiftleiste:").into());
                    zeilen.extend(crate::rss::umbrechen(VERDRAHTUNG, 70));
                }
                for (i, l) in zeilen.iter().enumerate() {
                    text(10, LISTE_Y + 10 + i as i32 * 18, l, if i < 2 { f } else { 0x505860 });
                }
            }
            for (k, m) in z.mesh.nachrichten[anfang..ende].iter().enumerate() {
                let y = LISTE_Y + k as i32 * ZEILE_H;
                let grund = if m.eigene { 0xE3EEFB } else if k % 2 == 0 { 0xFFFFFF } else { 0xF0F2F5 };
                sys::rechteck(4 << 16 | (FW - 10 - 50) as u32, (y as u32) << 16 | (ZEILE_H - 2) as u32, grund);
                let wer = if m.eigene { t("You", "Du").to_string() } else { z.mesh.name_von(m.von) };
                let mut kopf = format!("{wer}  {}", zeit_text(m.zeit));
                if m.direkt {
                    kopf.push_str(t("  (direct)", "  (direkt)"));
                }
                if m.eigene {
                    kopf.push_str(if m.weitergeleitet { t("  - relayed", "  - weitergeleitet") } else { t("  - sent", "  - gesendet") });
                }
                text(10, y + 2, &kopf, if m.eigene { 0x2A5DA8 } else { 0x6A4FB0 });
                text(10, y + 19, &kuerzen(&crate::rss::darstellbar(&m.text), 68), 0x101010);
            }
            pfeile(anfang > 0, z.oben > 0);
            knopf(K_SCHREIBEN, if an { 0x3A7BD5 } else { 0xD8DDE4 }, t("Write message...", "Nachricht schreiben..."), if an { 0xFFFFFF } else { 0x8A929C });
        }
        Reiter::Knoten => {
            if z.mesh.knoten.is_empty() {
                text(10, LISTE_Y + 10, t("No other nodes heard yet.", "Noch keine anderen Knoten gehört."), 0x505050);
            }
            let mut knoten: Vec<&mesh::Knoten> = z.mesh.knoten.iter().collect();
            knoten.sort_by_key(|k| std::cmp::Reverse(k.zuletzt_ms));
            for (k, kn) in knoten.iter().skip(z.oben).take(ZEILEN).enumerate() {
                let y = LISTE_Y + k as i32 * ZEILE_H;
                sys::rechteck(4 << 16 | (FW - 10 - 50) as u32, (y as u32) << 16 | (ZEILE_H - 2) as u32, if k % 2 == 0 { 0xFFFFFF } else { 0xF0F2F5 });
                // Kurzname im farbigen Kästchen (Farbe aus der Nummer)
                let farbe = 0x404040 | (kn.nummer & 0x7F7F7F);
                sys::rechteck(8 << 16 | 46, ((y + 4) as u32) << 16 | 28, farbe);
                let kurz = kuerzen(&crate::rss::darstellbar(&kn.kurz), 4);
                text(8 + (46 - 8 * kurz.chars().count() as i32) / 2, y + 10, &kurz, 0xFFFFFF);
                text(62, y + 2, &kuerzen(&crate::rss::darstellbar(&kn.lang), 40), 0x101010);
                let hops = match kn.hops {
                    Some(0) => t("direct", "direkt").to_string(),
                    Some(1) => t("1 hop", "1 Sprung").to_string(),
                    Some(n) => format!("{n} {}", t("hops", "Sprünge")),
                    None => "?".into(),
                };
                let info = format!("{}  {hops}  SNR {:.1} dB  {}", mesh::knoten_id(kn.nummer), kn.snr, vor_text(kn.zuletzt_ms, jetzt));
                text(62, y + 19, &info, 0x707A88);
            }
            pfeile(z.oben > 0, z.oben + ZEILEN < z.mesh.knoten.len());
        }
        Reiter::Info => {
            let m = &z.mesh;
            knopf(K_NAME, 0xD8DDE4, t("Change name...", "Name ändern..."), 0x202020);
            let e = &m.e;
            let zeilen: Vec<(String, u32)> = vec![
                (format!("{} {} ({})", t("This node:", "Dieser Knoten:"), crate::rss::darstellbar(&m.lang), m.kurz), 0x101010),
                (format!("ID {}", mesh::knoten_id(m.ich)), 0x505860),
                (funk_text(&z.funk).0, funk_text(&z.funk).1),
                (format!("{} LongFast  {} EU 868, {}.{:03} MHz", t("Channel", "Kanal"), t("Region", "Region"), e.frequenz_hz / 1_000_000, e.frequenz_hz / 1000 % 1000), 0x303840),
                (format!("SF {}, {} kHz, 4/{}, {} dBm", e.sf, e.bandbreite_hz / 1000, e.coderate, e.leistung_dbm), 0x505860),
                (format!("{} {:.1} % ({} 10 %)", t("Airtime last hour:", "Sendezeit letzte Stunde:"), m.sendezeit(jetzt_ms()) * 100.0, t("max", "höchstens")), 0x303840),
                (
                    format!(
                        "{} {}  {} {}  {} {}  {} {}",
                        t("Received", "Empfangen"),
                        m.zaehler.empfangen,
                        t("sent", "gesendet"),
                        m.zaehler.gesendet,
                        t("relayed", "weitergeleitet"),
                        m.zaehler.weitergeleitet,
                        t("unreadable", "nicht lesbar"),
                        m.zaehler.fremd
                    ),
                    0x505860,
                ),
                (t("Beta: radio only while this window is open; public channel only.", "Beta: Funk nur bei offenem Fenster; nur der öffentliche Kanal.").into(), 0xA06000),
            ];
            for (i, (s, f)) in zeilen.iter().enumerate() {
                text(10, LISTE_Y + 4 + i as i32 * 24, &kuerzen(s, if i == 0 { 50 } else { 74 }), *f);
            }
        }
    }
    if z.funk.is_err() && z.reiter != Reiter::Knoten {
        knopf(K_NEU_VERSUCHEN, 0xD8DDE4, t("Try again", "Erneut prüfen"), 0x202020);
    }
    if let Some((s, f)) = &z.meldung {
        text(z.reiter_unten_x(), h - 28, &kuerzen(s, 40), *f);
    }
    ZUSTAND.setzen(&format!(
        "{:?} {} N{} K{} S{} W{} o{} R{}",
        z.reiter,
        match &z.funk {
            Ok(_) => "an".to_string(),
            Err(e) => format!("{e:?}"),
        },
        z.mesh.nachrichten.len(),
        z.mesh.knoten.len(),
        z.mesh.zaehler.gesendet,
        z.mesh.zaehler.weitergeleitet,
        z.oben,
        z.mesh.nachrichten.iter().filter(|n| n.weitergeleitet).count(),
    ));
    MELDUNG.setzen(z.meldung.as_ref().map_or("", |m| m.0.as_str()));
    sys::neuzeichnen(2);
}

impl Zustand {
    /// Meldungen stehen rechts neben den Knöpfen unten.
    fn reiter_unten_x(&self) -> i32 {
        if self.funk.is_err() { 400 } else { 236 }
    }
}

fn schreiben(z: &mut Zustand) {
    if z.funk.is_err() {
        z.meldung = Some((funk_text(&z.funk).0, 0xB03030));
        return;
    }
    let Some(s) = crate::dateimanager::name_dialog(t("Message to everyone (public channel)", "Nachricht an alle (öffentlicher Kanal)"), "") else { return };
    z.meldung = match z.mesh.text_senden(jetzt_ms(), unix(), &s) {
        Ok(()) => {
            z.oben = 0;
            None
        }
        Err("zu lang") => Some((format!("{} ({} {})", t("Too long", "Zu lang"), mesh::MAX_TEXT, t("bytes max", "Bytes höchstens")), 0xB03030)),
        Err("Sendezeit") => Some((t("Airtime limit (10 %) reached - later", "Sendezeit-Grenze (10 %) erreicht - später").into(), 0xB03030)),
        Err(_) => None,
    };
}

fn name_aendern(z: &mut Zustand) {
    let Some(lang) = crate::dateimanager::name_dialog(t("Long name of this node", "Langer Name dieses Knotens"), &z.mesh.lang) else { return };
    let vorgabe: String = lang.chars().filter(|c| c.is_alphanumeric()).take(4).collect();
    let Some(kurz) = crate::dateimanager::name_dialog(t("Short name (max. 4 characters)", "Kurzname (höchstens 4 Zeichen)"), &vorgabe) else { return };
    // Grenzen von Meshtastic in Bytes (Umlaute zählen doppelt)
    let lang = mesh::kuerzen(lang.replace(';', ",").trim(), mesh::MAX_LANG);
    let kurz = mesh::kuerzen(kurz.replace(';', ",").trim(), mesh::MAX_KURZ);
    if lang.is_empty() || kurz.is_empty() {
        return;
    }
    z.mesh.lang = lang;
    z.mesh.kurz = kurz;
    crate::konfig::mesh_setzen(&format!("{:08x};{};{}", z.mesh.ich, z.mesh.lang, z.mesh.kurz));
    // gleich bekannt machen
    if z.funk.is_ok() {
        z.mesh.knoteninfo_senden(jetzt_ms(), mesh::RUNDRUF, 0);
    }
    z.meldung = Some((t("Name saved", "Name gespeichert").into(), 0x1E7B45));
}

/// Funk abfragen und Fälliges senden; true = neu zeichnen.
fn funk_schritt(z: &mut Zustand) -> bool {
    let Ok(f) = &mut z.funk else { return false };
    let mut neu = false;
    match f.abfragen() {
        Ok(Some(Ereignis::Empfangen { daten, rssi, snr })) => {
            let r = z.mesh.empfangen(jetzt_ms(), unix(), &daten, rssi, snr);
            sys::debug_text(&format!("Meshtastic: {} B, RSSI {rssi}, SNR {snr:.1} – {r:?}", daten.len()));
            neu = r != Neu::Nichts || z.reiter == Reiter::Info;
            if r == Neu::Nachricht && z.reiter == Reiter::Chat {
                z.oben = 0;
            }
        }
        Ok(Some(Ereignis::Gesendet)) => {
            if let Some(n) = z.sendet.take() {
                z.mesh.gesendet(jetzt_ms(), n);
            }
            neu = true;
        }
        Ok(Some(Ereignis::Kaputt) | None) => {}
        Err(e) => {
            sys::debug_text(&format!("Meshtastic: Funkfehler {e:?}"));
            z.funk = Err(e);
            // eine laufende Sendung kommt nie mehr an (Review Z47)
            z.sendet = None;
            return true;
        }
    }
    if z.sendet.is_none() {
        if let Ok(f) = &mut z.funk {
            if let Some(p) = z.mesh.faellig(jetzt_ms(), f.belegt()) {
                let n = p.len();
                match f.senden(&p) {
                    Ok(()) => z.sendet = Some(n),
                    Err(e) => {
                        z.funk = Err(e);
                        z.sendet = None;
                    }
                }
                neu = true;
            }
        }
    }
    neu
}

fn funk_starten() -> Result<Sx1262, Fehler> {
    if !sx1262::hat_bus() {
        return Err(Fehler::KeinBus);
    }
    let r = Sx1262::starten(mesh::LONGFAST_EU868);
    sys::debug_text(&format!("Meshtastic: Funk {:?}", r.as_ref().map(|_| "an")));
    r
}

/// Programm „meshtastic“.
pub fn programm() {
    let (ich, lang, kurz) = eigene_daten();
    let mut z = Zustand { mesh: Mesh::neu(ich, &lang, &kurz, zufall()), funk: funk_starten(), reiter: Reiter::Chat, oben: 0, meldung: None, sendet: None };
    sys::maske(0x27);
    zeichnen(&z);
    loop {
        let ereignis = if z.funk.is_ok() { sys::warte_ereignis_max(5) } else { sys::warte_ereignis() };
        match ereignis {
            1 => zeichnen(&z),
            3 => {
                let id = sys::knopf_id() >> 8;
                z.meldung = None;
                match id {
                    1 => {
                        if let Ok(f) = std::mem::replace(&mut z.funk, Err(Fehler::KeinModul)) {
                            f.aus();
                        }
                        return;
                    }
                    K_SCHREIBEN => schreiben(&mut z),
                    K_NAME => name_aendern(&mut z),
                    K_NEU_VERSUCHEN => {
                        z.funk = funk_starten();
                        z.sendet = None;
                        if z.funk.is_err() {
                            z.meldung = Some((t("Still no module", "Immer noch kein Modul").into(), 0xB03030));
                        }
                    }
                    K_HOCH | K_RUNTER => blaettern(&mut z, if id == K_HOCH { -1 } else { 1 }),
                    id if (K_REITER..K_REITER + 3).contains(&id) => {
                        z.reiter = [Reiter::Chat, Reiter::Knoten, Reiter::Info][(id - K_REITER) as usize];
                        z.oben = 0;
                    }
                    _ => {}
                }
                zeichnen(&z);
            }
            6 => {
                let s = sys::maus(7) as i16 as i32;
                if s != 0 {
                    blaettern(&mut z, s.signum());
                    zeichnen(&z);
                }
            }
            _ => {}
        }
        if funk_schritt(&mut z) {
            zeichnen(&z);
        }
    }
}

/// Hoch = ältere Nachrichten bzw. weiter oben in der Knotenliste.
fn blaettern(z: &mut Zustand, richtung: i32) {
    let schritt = ZEILEN as i32 - 1;
    match z.reiter {
        Reiter::Chat => {
            let max = z.mesh.nachrichten.len().saturating_sub(ZEILEN) as i32;
            z.oben = (z.oben as i32 - richtung * schritt).clamp(0, max) as usize;
        }
        Reiter::Knoten => {
            let max = z.mesh.knoten.len().saturating_sub(ZEILEN) as i32;
            z.oben = (z.oben as i32 + richtung * schritt).clamp(0, max) as usize;
        }
        Reiter::Info => {}
    }
}
