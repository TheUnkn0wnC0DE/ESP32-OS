//! WLAN-Liste (W3) für die Einstellungen und die Ersteinrichtung: Zustand
//! und Knöpfe oben, darunter die gefundenen Netze (Signal, Name, Sicherheit,
//! gemerkt), zum Wischen oder Blättern. Tippen auf ein Netz verbindet: gemerkte Netze sofort,
//! sonst nach dem Passwort-Dialog (Bildschirmtastatur). Nach Erfolg wird
//! das Netz gemerkt (W4); „×“ vergisst es. Die Knöpfe liegen ab `basis`.

use crate::ui::{self, Art, Lage, Schrift, Zeichen};
use kern::sprache::t;
use kern::sys;
use kern::wlan::{self, Netz};

/// Knopf-Versätze ab `basis`.
pub const SUCHEN: u32 = 0;
pub const TRENNEN: u32 = 1;
pub const HOCH: u32 = 2;
pub const RUNTER: u32 = 3;
pub const ZEILE: u32 = 10;
pub const VERGESSEN: u32 = 30;
/// Zeilenhöhe der Netzliste.
pub const ZEILE_H: i32 = 44;

/// Zeichen zur Signalstärke.
pub fn zeichen(rssi: i32) -> Zeichen {
    match wlan::balken(rssi) {
        0 => Zeichen::Wlan0,
        1 => Zeichen::Wlan1,
        2 => Zeichen::Wlan2,
        _ => Zeichen::Wlan3,
    }
}

/// Zustand der Liste in einem Programm.
#[derive(Default)]
pub struct Liste {
    pub netze: Vec<Netz>,
    /// Erste sichtbare Zeile (Blättern).
    pub erste: usize,
    pub meldung: String,
    /// Meldung ist ein Erfolg (grün statt rot).
    pub meldung_ok: bool,
    /// Mindestens einmal gesucht.
    pub gesucht: bool,
}

/// Zustandszeile.
pub fn zustand_text() -> String {
    if !wlan::vorhanden() {
        return t("Wi-Fi not available", "WLAN nicht verfügbar").to_string();
    }
    let z = wlan::zustand();
    if z.verbunden {
        let ip = z.ip;
        let d = z.dns;
        // Namensserver mit anzeigen: hilft, wenn Seiten nicht laden (24.11.)
        let dns = if d == [0; 4] { "-".to_string() } else { format!("{}.{}.{}.{}", d[0], d[1], d[2], d[3]) };
        format!("{}.{}.{}.{}, DNS {dns}, {} dBm{}", ip[0], ip[1], ip[2], ip[3], z.rssi, if z.he { ", Wi-Fi 6" } else { "" })
    } else if z.verbindet {
        t("Connecting...", "Verbinde...").to_string()
    } else if !z.bereit {
        t("Wi-Fi is starting...", "WLAN startet...").to_string()
    } else {
        t("Not connected", "Nicht verbunden").to_string()
    }
}

/// Höhe des Kopfs über der Liste.
const KOPF: i32 = 58;

/// Liste in `l` zeichnen: oben Zustand und Knöpfe, darunter `zeilen` Netze ab
/// `erste`; Knöpfe ab `basis`.
pub fn zeichnen(li: &Liste, l: Lage, zeilen: usize, basis: u32) {
    if kern::thema::oldschool() {
        return crate::alt::seiten::wlan_liste(li, l.1, zeilen, basis);
    }
    let f = ui::farben();
    let (x, y, w, _) = l;
    let z = wlan::zustand();
    let mit = wlan::verbunden_mit();
    let b = 112;
    let trennen = z.verbunden || z.verbindet;
    let platz = w - (b + 8) * (1 + i32::from(trennen)) - 8;
    sys::malen(|m| {
        let titel = mit.as_deref().map(wlan::anzeigename).unwrap_or_else(|| t("Wi-Fi", "WLAN").to_string());
        ui::z_text(m, x, y + 18, platz, Schrift::TextFett, &titel, f.text);
        ui::z_text(m, x, y + 38, platz, Schrift::Klein, &zustand_text(), if z.verbunden { f.gruen } else { f.text2 });
    });
    if wlan::vorhanden() {
        ui::knopf(basis + SUCHEN, (x + w - b, y + 6, b, 40), Art::Normal, t("Search", "Suchen"));
        if trennen {
            ui::knopf(basis + TRENNEN, (x + w - 2 * b - 8, y + 6, b, 40), Art::Normal, t("Disconnect", "Trennen"));
        }
    }
    let bekannt = wlan::bekannte();
    let ly = y + KOPF;
    let blaettern = li.netze.len() > zeilen;
    let lw = if blaettern { w - 52 } else { w };
    for k in 0..zeilen {
        let zy = ly + k as i32 * ZEILE_H;
        let Some(n) = li.netze.get(li.erste + k) else { break };
        let ist = mit.as_deref() == Some(n.ssid.as_str());
        let gemerkt = bekannt.contains(&n.ssid);
        let mut info = n.sicherheit.name().to_string();
        if n.ax {
            info.push_str(", Wi-Fi 6");
        }
        if ist {
            info = t("connected", "verbunden").into();
        } else if gemerkt {
            info = format!("{}, {info}", t("saved", "gemerkt"));
        }
        let name = wlan::anzeigename(&n.ssid);
        let geht = n.sicherheit.unterstuetzt();
        let rechts = x + lw - if gemerkt { 46 } else { 6 };
        sys::malen(|m| {
            if ist {
                ui::z_schleier(m, (x - 6, zy, lw + 6, ZEILE_H - 2), 12, (kern::thema::akzent(), if f.dunkel { 80 } else { 36 }));
            }
            let cy = zy + ZEILE_H / 2 - 1;
            ui::z_zeichen(m, x + 14, cy, 20, zeichen(n.rssi), if ist { kern::thema::akzent_text() } else { f.text });
            let ib = kern::glatt::breite(Schrift::Klein, &info).min(180);
            ui::z_text(m, x + 34, cy, rechts - x - 44 - ib, if ist { Schrift::TextFett } else { Schrift::Text }, &name, if geht { f.text } else { f.text3 });
            ui::z_rechts(m, rechts, cy, 180, Schrift::Klein, &info, f.text2);
            if gemerkt {
                ui::z_zeichen(m, x + lw - 22, cy, 16, Zeichen::Zu, f.text2);
            }
            if !ist && k + 1 < zeilen && li.erste + k + 1 < li.netze.len() {
                ui::z_linie(m, f, x + 34, zy + ZEILE_H - 1, lw - 34);
            }
        });
        ui::ziel(basis + ZEILE + k as u32, (x - 6, zy, if gemerkt { lw - 38 } else { lw + 6 }, ZEILE_H - 1));
        if gemerkt {
            ui::ziel(basis + VERGESSEN + k as u32, (x + lw - 44, zy, 44, ZEILE_H - 1));
        }
    }
    if blaettern {
        let h = zeilen as i32 * ZEILE_H / 2 - 5;
        ui::knopf_mit(basis + HOCH, (x + w - 44, ly, 44, h), if li.erste > 0 { Art::Normal } else { Art::Aus }, Some(Zeichen::Hoch), "");
        ui::knopf_mit(basis + RUNTER, (x + w - 44, ly + h + 8, 44, h), if li.erste + zeilen < li.netze.len() { Art::Normal } else { Art::Aus }, Some(Zeichen::Runter), "");
    }
    if li.gesucht && li.netze.is_empty() && wlan::vorhanden() {
        ui::mitte(x, ly + 60, w, Schrift::Text, t("No networks found", "Keine Netze gefunden"), f.text2);
    }
}

/// Suchen (blockiert einige Sekunden; vorher „Suche...“ anzeigen).
pub fn suchen(l: &mut Liste, neu: &mut dyn FnMut(&Liste)) {
    l.meldung = t("Searching for networks...", "Suche Netze...").to_string();
    neu(l);
    match wlan::suchen() {
        Ok(n) => {
            l.netze = n;
            l.erste = 0;
            l.meldung.clear();
            l.meldung_ok = false;
        }
        Err(e) => l.meldung = format!("{} ({e})", t("Search failed", "Suche fehlgeschlagen")),
    }
    l.gesucht = true;
}

/// Auf das Ergebnis eines Verbindungsauftrags warten (höchstens 25 s),
/// dabei neu zeichnen. Schliessen (Knopf 1) beendet das Programm.
fn warten(l: &mut Liste, name: &str, neu: &mut dyn FnMut(&Liste)) {
    l.meldung = format!("{} {name}...", t("Connecting to", "Verbinde mit"));
    neu(l);
    for _ in 0..250 {
        match sys::warte_ereignis_max(10) {
            1 => neu(l),
            3 if sys::knopf_id() >> 8 == 1 => sys::ende(),
            _ => {}
        }
        let z = wlan::zustand();
        if z.verbunden {
            l.meldung = format!("{} {name}", t("Connected to", "Verbunden mit"));
            l.meldung_ok = true;
            return;
        }
        if !z.verbindet {
            l.meldung = format!("{}: {}", t("Not connected", "Nicht verbunden"), wlan::grund_text(z.grund));
            return;
        }
    }
    l.meldung = t("Connection timed out", "Zeitüberschreitung beim Verbinden").to_string();
}

/// Knopf behandeln (`true` = gehörte zur Liste).
pub fn knopf_behandeln(l: &mut Liste, id: u32, basis: u32, zeilen: usize, neu: &mut dyn FnMut(&Liste)) -> bool {
    let Some(r) = id.checked_sub(basis) else { return false };
    l.meldung_ok = false;
    match r {
        SUCHEN => suchen(l, neu),
        TRENNEN => {
            wlan::trennen();
            l.meldung = t("Disconnected", "Getrennt").to_string();
            l.meldung_ok = true;
        }
        HOCH => l.erste = l.erste.saturating_sub(zeilen),
        RUNTER => {
            if l.erste + zeilen < l.netze.len() {
                l.erste += zeilen;
            }
        }
        r if (ZEILE..ZEILE + zeilen as u32).contains(&r) => {
            let Some(n) = l.netze.get(l.erste + (r - ZEILE) as usize).cloned() else { return true };
            let name = wlan::anzeigename(&n.ssid);
            if !n.sicherheit.unterstuetzt() {
                l.meldung = format!("{name}: {} ({})", t("not supported", "nicht unterstützt"), n.sicherheit.name());
                return true;
            }
            if wlan::verbunden_mit().as_deref() == Some(n.ssid.as_str()) {
                l.meldung = format!("{} {name}", t("Already connected to", "Schon verbunden mit"));
                l.meldung_ok = true;
                return true;
            }
            let passwort = if let Some(p) = wlan::passwort_von(&n.ssid) {
                p
            } else if n.sicherheit.braucht_passwort() {
                let titel = format!("{} {name}", t("Password for", "Passwort für"));
                let vorgabe = wlan::test_passwort(&n.ssid).unwrap_or_default();
                match crate::dateimanager::passwort_dialog(&titel, &vorgabe) {
                    Some(p) => p,
                    None => {
                        neu(l);
                        return true;
                    }
                }
            } else {
                String::new()
            };
            match wlan::verbinden(&n.ssid, &passwort, true) {
                Ok(()) => warten(l, &name, neu),
                Err(e) => l.meldung = format!("{} ({e})", t("Could not connect", "Verbinden nicht möglich")),
            }
        }
        r if (VERGESSEN..VERGESSEN + zeilen as u32).contains(&r) => {
            if let Some(n) = l.netze.get(l.erste + (r - VERGESSEN) as usize).cloned() {
                let ok = wlan::vergessen(&n.ssid);
                l.meldung_ok = ok;
                l.meldung = if ok {
                    format!("{}: {}", wlan::anzeigename(&n.ssid), t("forgotten", "vergessen"))
                } else {
                    t("Could not save", "Nicht gespeichert").to_string()
                };
            }
        }
        _ => return false,
    }
    true
}
