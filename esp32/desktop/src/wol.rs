//! Z58: Wake-on-LAN – Rechner im eigenen Netz aufwecken.
//!
//! Gespeicherte Geräte (Name und MAC, Schlüssel `wol` der Konfiguration,
//! höchstens [`MAX`]) stehen als Liste da; „Wecken“ schickt das „Magic
//! Packet“ (6 × 0xFF, dann 16 × die MAC) per UDP an Port 9 – an die
//! Rundsendeadresse 255.255.255.255 und an die des eigenen Netzes. Ob der
//! Rechner aufwacht, hängt an seinen Einstellungen (BIOS, Netzwerkkarte);
//! eine Antwort gibt es nicht. „Neues Gerät“ fragt Name und MAC ab,
//! „Löschen“ will einen zweiten Tipp.

use kern::sprache::t;
use kern::sys;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering::Relaxed};

const FX: i32 = 60;
const FY: i32 = 10;
const FW: i32 = 520;
const FH: i32 = 296;
pub const MAX: usize = 5;
const K_NEU: u32 = 2;
/// Wecken: 10 + Zeile, Löschen: 20 + Zeile.
pub const K_WECKEN: u32 = 10;
pub const K_LOESCHEN: u32 = 20;
const ZEILE_Y: i32 = 46;
const ZEILE_H: i32 = 34;

/// Für Tests: statt der Rundsendeadressen an diese Adresse senden (0 = aus).
pub static TEST_ZIEL_IP: AtomicU32 = AtomicU32::new(0);
pub static TEST_ZIEL_PORT: AtomicU16 = AtomicU16::new(0);

/// MAC aus Text lesen: „AA:BB:CC:DD:EE:FF“, mit „-“ oder ohne Trenner.
pub fn mac_lesen(s: &str) -> Option<[u8; 6]> {
    let hex: String = s.chars().filter(|c| !matches!(c, ':' | '-' | ' ' | '.')).collect();
    if hex.len() != 12 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut m = [0u8; 6];
    for (i, b) in m.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(m)
}

pub fn mac_text(m: &[u8; 6]) -> String {
    m.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// Das „Magic Packet“: 6 × 0xFF, dann 16 × die MAC (102 Bytes).
pub fn paket(m: &[u8; 6]) -> Vec<u8> {
    let mut p = vec![0xFF; 6];
    for _ in 0..16 {
        p.extend_from_slice(m);
    }
    p
}

/// Geräteliste aus der Konfiguration (`Name=MAC;…`).
pub fn geraete_lesen(s: &str) -> Vec<(String, [u8; 6])> {
    s.split(';')
        .filter_map(|e| {
            let (n, m) = e.rsplit_once('=')?;
            Some((n.trim().to_string(), mac_lesen(m)?))
        })
        .filter(|(n, _)| !n.is_empty())
        .take(MAX)
        .collect()
}

pub fn geraete_text(g: &[(String, [u8; 6])]) -> String {
    g.iter().map(|(n, m)| format!("{}={}", n.replace([';', '='], " "), mac_text(m))).collect::<Vec<_>>().join(";")
}

/// Rundsendeadresse des eigenen Netzes (IP | ¬Maske), wenn verbunden.
pub fn netz_rundsendung(ip: [u8; 4], maske: [u8; 4]) -> Option<[u8; 4]> {
    (ip != [0; 4] && maske != [0; 4]).then(|| std::array::from_fn(|i| ip[i] | !maske[i]))
}

/// Paket senden; Ok(Anzahl der Ziele).
fn senden(m: &[u8; 6]) -> Result<usize, String> {
    let p = paket(m);
    let test = TEST_ZIEL_PORT.load(Relaxed);
    let ziele: Vec<SocketAddrV4> = if test != 0 {
        vec![SocketAddrV4::new(Ipv4Addr::from(TEST_ZIEL_IP.load(Relaxed)), test)]
    } else {
        let z = kern::wlan::zustand();
        if !z.verbunden {
            return Err(t("Not connected to Wi-Fi", "Nicht mit WLAN verbunden").into());
        }
        let mut v = vec![SocketAddrV4::new(Ipv4Addr::BROADCAST, 9)];
        if let Some(b) = netz_rundsendung(z.ip, z.maske).filter(|b| *b != [255; 4]) {
            v.push(SocketAddrV4::new(Ipv4Addr::from(b), 9));
        }
        v
    };
    kern::geschuetzt(|| {
        let s = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        s.set_broadcast(true).map_err(|e| e.to_string())?;
        let mut n = 0;
        let mut fehler = None;
        for z in &ziele {
            match s.send_to(&p, z) {
                Ok(_) => n += 1,
                Err(e) => fehler = Some(e.to_string()),
            }
        }
        if n == 0 { Err(fehler.unwrap_or_default()) } else { Ok(n) }
    })
}

fn text(x: i32, y: i32, s: &str, farbe: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

/// Lage (Arbeitsbereich) des Knopfs Wecken/Löschen der Zeile `i`.
pub fn knopf_lage(id: u32) -> (i32, i32, i32, i32) {
    match id {
        K_NEU => (8, 4, 180, 34),
        id if id >= K_LOESCHEN => (FW - 10 - 96, ZEILE_Y + (id - K_LOESCHEN) as i32 * ZEILE_H, 86, ZEILE_H - 4),
        id => (FW - 10 - 96 - 106, ZEILE_Y + (id - K_WECKEN) as i32 * ZEILE_H, 100, ZEILE_H - 4),
    }
}

/// Bildschirm-Mitte eines Knopfs (für Tests).
pub fn knopf_mitte(id: u32) -> (i32, i32) {
    let skin = kern::kern_abschnitt(|| kern::fenster::mit_welt(|w| w.skin.hoehe));
    let (x, y, w, h) = knopf_lage(id);
    (FX + 5 + x + w / 2, FY + skin + y + h / 2)
}

struct Zustand {
    geraete: Vec<(String, [u8; 6])>,
    /// Zeile, deren „Löschen“ einmal angetippt wurde.
    loeschen: Option<usize>,
    meldung: Option<(String, u32)>,
}

fn knopf(id: u32, farbe: u32, s: &str, tf: u32) {
    let (x, y, w, h) = knopf_lage(id);
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, farbe);
    text(x + (w - 8 * s.chars().count() as i32) / 2, y + (h - 16) / 2, s, tf);
}

fn zeichnen(z: &Zustand) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xF2F4F7, 0, Some("Wake-on-LAN"));
    knopf(K_NEU, 0x3A7BD5, t("New device", "Neues Gerät"), 0xFFFFFF);
    if z.geraete.is_empty() {
        text(12, ZEILE_Y + 8, t("No devices yet. Add one with its MAC", "Noch keine Geräte. Mit „Neues Gerät“"), 0x505050);
        text(12, ZEILE_Y + 28, t("address (network settings of the PC).", "und der MAC-Adresse (aus dem PC) anlegen."), 0x505050);
    }
    for (i, (n, m)) in z.geraete.iter().enumerate() {
        let y = ZEILE_Y + i as i32 * ZEILE_H;
        let n: String = n.chars().take(22).collect();
        text(12, y + 2, &n, 0x101010);
        text(12, y + 18, &mac_text(m), 0x606A78);
        knopf(K_WECKEN + i as u32, 0x2E9E6F, t("Wake", "Wecken"), 0xFFFFFF);
        let sicher = z.loeschen == Some(i);
        knopf(K_LOESCHEN + i as u32, if sicher { 0xC04040 } else { 0xD8DDE4 }, if sicher { t("Sure?", "Sicher?") } else { t("Delete", "Löschen") }, if sicher { 0xFFFFFF } else { 0x202020 });
    }
    if let Some((m, f)) = &z.meldung {
        text(12, ZEILE_Y + MAX as i32 * ZEILE_H + 8, m, *f);
    }
    sys::neuzeichnen(2);
}

fn speichern(z: &Zustand) {
    crate::konfig::wol_setzen(&geraete_text(&z.geraete));
}

/// Neues Gerät: Name, dann MAC abfragen.
fn neu(z: &mut Zustand) {
    if z.geraete.len() >= MAX {
        z.meldung = Some((t("List is full (5 devices)", "Liste ist voll (5 Geräte)").into(), 0xB03030));
        return;
    }
    let Some(name) = crate::dateimanager::name_dialog(t("Device name", "Name des Geräts"), "") else { return };
    let Some(mac) = crate::dateimanager::name_dialog(t("MAC address (AA:BB:CC:DD:EE:FF)", "MAC-Adresse (AA:BB:CC:DD:EE:FF)"), "") else { return };
    match mac_lesen(&mac) {
        Some(m) => {
            z.geraete.push((name.replace([';', '='], " "), m));
            speichern(z);
            z.meldung = Some((format!("{} {}", t("Saved:", "Gespeichert:"), mac_text(&m)), 0x206030));
        }
        None => z.meldung = Some((t("Invalid MAC address", "Ungültige MAC-Adresse").into(), 0xB03030)),
    }
}

/// Programm „wol“.
pub fn programm() {
    let mut z = Zustand { geraete: geraete_lesen(&crate::konfig::wol()), loeschen: None, meldung: None };
    loop {
        match sys::warte_ereignis() {
            1 => zeichnen(&z),
            2 => while sys::taste() & 0xFF != 1 {},
            3 => {
                let id = sys::knopf_id() >> 8;
                let loeschen_vorher = z.loeschen.take();
                match id {
                    1 => return,
                    K_NEU => neu(&mut z),
                    id if (K_WECKEN..K_WECKEN + MAX as u32).contains(&id) => {
                        if let Some((n, m)) = z.geraete.get((id - K_WECKEN) as usize).cloned() {
                            z.meldung = Some(match senden(&m) {
                                Ok(_) => {
                                    sys::debug_text(&format!("Wake-on-LAN: Paket an {}", mac_text(&m)));
                                    (format!("{} {n}", t("Wake-up packet sent to", "Weckpaket gesendet an")), 0x206030)
                                }
                                Err(e) => (format!("{} {e}", t("Error:", "Fehler:")), 0xB03030),
                            });
                        }
                    }
                    id if (K_LOESCHEN..K_LOESCHEN + MAX as u32).contains(&id) => {
                        let i = (id - K_LOESCHEN) as usize;
                        if loeschen_vorher == Some(i) && i < z.geraete.len() {
                            let (n, _) = z.geraete.remove(i);
                            speichern(&z);
                            z.meldung = Some((format!("{} {n}", t("Deleted:", "Gelöscht:")), 0x505050));
                        } else {
                            z.loeschen = Some(i);
                            z.meldung = None;
                        }
                    }
                    _ => {}
                }
                zeichnen(&z);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_paket_liste() {
        let m = [0x00, 0x1A, 0x2B, 0x3C, 0x4D, 0x5E];
        assert_eq!(mac_lesen("00:1a:2b:3c:4d:5e"), Some(m));
        assert_eq!(mac_lesen("00-1A-2B-3C-4D-5E"), Some(m));
        assert_eq!(mac_lesen("001A2B3C4D5E"), Some(m));
        assert_eq!(mac_lesen("00:1A:2B:3C:4D"), None);
        assert_eq!(mac_lesen("00:1A:2B:3C:4D:ZZ"), None);
        assert_eq!(mac_text(&m), "00:1A:2B:3C:4D:5E");
        let p = paket(&m);
        assert_eq!(p.len(), 102);
        assert_eq!(&p[..6], &[0xFF; 6]);
        assert_eq!(&p[96..], &m);
        let g = vec![("PC Büro".to_string(), m), ("NAS".to_string(), [1, 2, 3, 4, 5, 6])];
        assert_eq!(geraete_lesen(&geraete_text(&g)), g);
        assert_eq!(geraete_lesen("kaputt;=00:11:22:33:44:55;X=zz"), vec![]);
        assert_eq!(netz_rundsendung([192, 168, 1, 23], [255, 255, 255, 0]), Some([192, 168, 1, 255]));
        assert_eq!(netz_rundsendung([0; 4], [255, 255, 255, 0]), None);
    }
}
