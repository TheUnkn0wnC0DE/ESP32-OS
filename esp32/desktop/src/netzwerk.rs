//! Z46: Netzwerk-Werkzeuge für das eigene Netz. Vier Reiter:
//!
//! - „Info“: eigene Adresse, Maske, Gateway, DNS, MAC, Netz, Signal, Kanal;
//!   „Prüfen“ testet, ob das Internet erreichbar ist (TCP 1.1.1.1:443).
//! - „Ping“: zehn Versuche zum Ziel (Name oder IP, Standard: Gateway). Ein
//!   echter ICMP-Ping geht über `std::net` nicht; gemessen wird die Zeit
//!   für den TCP-Verbindungsaufbau auf Port 80 – eine Ablehnung zählt als
//!   Antwort (das Gerät ist da). So steht es auch in der App.
//! - „Geräte“: sucht im eigenen /24-Netz Geräte (TCP 80, kurze Wartezeit,
//!   Antwort oder Ablehnung = Gerät da). Antippen prüft seine Ports.
//! - „Ports“: übliche Ports eines Ziels (offen/zu).
//!
//! Geräte- und Portsuche nur für private Adressen (eigenes Netz) – keine
//! fremden Rechner. Lange Abläufe zeichnen zwischendurch und lassen sich
//! über das Kreuz beenden.

use kern::sprache::t;
use kern::sys;
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};
use std::time::{Duration, Instant};

// Fenster (Bildschirmkoordinaten) – Arbeitsbereich 610 × 253
pub const FX: i32 = 10;
pub const FY: i32 = 4;
pub const FW: i32 = 620;
pub const FH: i32 = 306;

/// Reiter (Arbeitsbereich); der i-te bei x + i·108
pub const REITER: (i32, i32, i32, i32) = (4, 4, 104, 34);
/// „Ziel“ und „Start“ rechts oben
pub const ZIEL: (i32, i32, i32, i32) = (442, 4, 80, 34);
pub const START: (i32, i32, i32, i32) = (526, 4, 80, 34);
/// Gerätezeilen (Reiter „Geräte“)
pub const ZEILE_Y: i32 = 70;
pub const ZEILE_H: i32 = 26;
pub const ZEILEN: usize = 6;

const K_REITER: u32 = 10;
const K_ZIEL: u32 = 20;
const K_START: u32 = 21;
const K_GERAET: u32 = 30;
const K_HOCH: u32 = 40;
const K_RUNTER: u32 = 41;

/// Übliche Ports (Nummer, Dienst).
pub const PORTS: [(u16, &str); 16] = [
    (21, "FTP"),
    (22, "SSH"),
    (23, "Telnet"),
    (53, "DNS"),
    (80, "HTTP"),
    (139, "NetBIOS"),
    (443, "HTTPS"),
    (445, "SMB"),
    (554, "RTSP"),
    (631, "IPP"),
    (1883, "MQTT"),
    (3389, "RDP"),
    (5000, "UPnP"),
    (8080, "HTTP-alt"),
    (8443, "HTTPS-alt"),
    (9100, "Print"),
];

/// Port für Ping und Gerätesuche (Testhaken: am PC antwortet ein
/// geschlossener Port erst nach Sekunden, der Test lauscht selbst).
pub static PRUEF_PORT: AtomicU16 = AtomicU16::new(80);
/// Testhaken: zusätzlicher Port in der Portliste (0 = keiner).
pub static ZUSATZ_PORT: AtomicU16 = AtomicU16::new(0);
/// Testhaken: Suchbereich statt des eigenen /24 (erste IP und Anzahl;
/// Anzahl 0 = eigenes Netz). Tests suchen nur in 127.0.0.x, nie im echten
/// Netz. Zwei 32-Bit-Werte: RISC-V-32 hat keine 64-Bit-Atomics.
static TEST_START: AtomicU32 = AtomicU32::new(0);
static TEST_ANZAHL: AtomicU32 = AtomicU32::new(0);

pub fn test_bereich_setzen(start: [u8; 4], anzahl: u8) {
    TEST_START.store(u32::from_be_bytes(start), Ordering::Relaxed);
    TEST_ANZAHL.store(anzahl as u32, Ordering::Relaxed);
}

static ZULETZT: crate::Textmerker = crate::Textmerker::neu();

/// Zustand für die Tests: „Offen …, Reiter R, Ping …, Geräte …, Ziel Z“.
pub fn zuletzt() -> String {
    ZULETZT.holen()
}

/// Private Adresse (eigenes Netz): 10/8, 172.16/12, 192.168/16, 127/8,
/// 169.254/16.
pub fn privat(ip: [u8; 4]) -> bool {
    let a = Ipv4Addr::from(ip);
    a.is_private() || a.is_loopback() || a.is_link_local()
}

/// Mittel, kleinste und grösste Zeit (ms) und Verlust in Prozent.
pub fn auswerten(zeiten: &[Option<u32>]) -> Option<(u32, u32, u32, u32)> {
    if zeiten.is_empty() {
        return None;
    }
    let ok: Vec<u32> = zeiten.iter().flatten().copied().collect();
    let verlust = ((zeiten.len() - ok.len()) * 100 / zeiten.len()) as u32;
    if ok.is_empty() {
        return Some((0, 0, 0, verlust));
    }
    let mittel = ok.iter().sum::<u32>() / ok.len() as u32;
    Some((mittel, *ok.iter().min().unwrap_or(&0), *ok.iter().max().unwrap_or(&0), verlust))
}

/// Ergebnis eines Verbindungsversuchs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Antwort {
    /// Verbunden (Port offen) nach ms
    Offen(u32),
    /// Abgelehnt (Gerät da, Port zu) nach ms
    Zu(u32),
    /// Keine Antwort
    Still,
}

fn versuch(ip: [u8; 4], port: u16, warten: Duration) -> Antwort {
    let start = Instant::now();
    let r = kern::geschuetzt(|| TcpStream::connect_timeout(&SocketAddrV4::new(Ipv4Addr::from(ip), port).into(), warten));
    let ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
    match r {
        Ok(_) => Antwort::Offen(ms),
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => Antwort::Zu(ms),
        Err(_) => Antwort::Still,
    }
}

fn ip_text(ip: [u8; 4]) -> String {
    Ipv4Addr::from(ip).to_string()
}

#[derive(Default)]
struct Werkzeug {
    reiter: u8,
    ziel: String,
    /// Ping: Zeiten der Versuche (None = keine Antwort)
    ping: Vec<Option<u32>>,
    ping_ip: Option<[u8; 4]>,
    /// Geräte: (IP, ms)
    geraete: Vec<([u8; 4], u32)>,
    fortschritt: Option<(u32, u32)>,
    oben: usize,
    /// Ports: (Port, Dienst, offen?) – None = noch nicht geprüft
    ports: Vec<(u16, &'static str, Option<bool>)>,
    ports_ip: Option<[u8; 4]>,
    internet: Option<Option<u32>>,
    meldung: Option<(String, u32)>,
}

fn text(x: i32, y: i32, s: &str, farbe: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn knopf(id: u32, (x, y, w, h): (i32, i32, i32, i32), farbe: u32, beschriftung: &str, schrift: u32) {
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, farbe);
    let breite = beschriftung.chars().count() as i32 * 8;
    text(x + (w - breite) / 2, y + (h - 16) / 2, beschriftung, schrift);
}

fn rechteck(x: i32, y: i32, w: i32, h: i32, farbe: u32) {
    if w > 0 && h > 0 {
        sys::rechteck((x as u32) << 16 | w as u32, (y as u32) << 16 | h as u32, farbe);
    }
}

fn info_zeichnen(w: &Werkzeug) {
    let z = kern::wlan::zustand();
    let netz = kern::wlan::verbunden_mit();
    let zeilen: Vec<(&str, String)> = if z.verbunden {
        vec![
            (t("Network", "Netz"), netz.unwrap_or_default()),
            (t("Address", "Adresse"), ip_text(z.ip)),
            (t("Netmask", "Netzmaske"), ip_text(z.maske)),
            ("Gateway", ip_text(z.gateway)),
            ("DNS", ip_text(z.dns)),
            ("MAC", z.mac.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")),
            (t("Signal", "Signal"), format!("{} dBm, {} {}{}", z.rssi, t("channel", "Kanal"), z.kanal, if z.he { ", Wi-Fi 6" } else { "" })),
        ]
    } else {
        vec![(t("Wi-Fi", "WLAN"), t("not connected", "nicht verbunden").to_string())]
    };
    for (i, (k, v)) in zeilen.iter().enumerate() {
        let y = 50 + i as i32 * 22;
        text(12, y, k, 0x50606F);
        text(140, y, v, 0x202020);
    }
    let (s, f) = match w.internet {
        None => (t("Internet: not checked yet", "Internet: noch nicht geprüft").to_string(), 0x50606F),
        Some(Some(ms)) => (format!("{} ({ms} ms)", t("Internet: reachable", "Internet: erreichbar")), 0x2E9E6F),
        Some(None) => (t("Internet: not reachable", "Internet: nicht erreichbar").to_string(), 0xB03020),
    };
    text(12, 50 + 7 * 22 + 6, &s, f);
}

fn ping_zeichnen(w: &Werkzeug) {
    let ziel = match w.ping_ip {
        Some(ip) if ip_text(ip) != w.ziel => format!("{} ({})", w.ziel, ip_text(ip)),
        _ => w.ziel.clone(),
    };
    text(12, 48, &format!("{} {ziel}", t("Target:", "Ziel:")), 0x202020);
    let port = PRUEF_PORT.load(Ordering::Relaxed);
    text(12, 66, &format!("{} {port})", t("Time to open a TCP connection (port", "Zeit für den TCP-Verbindungsaufbau (Port")), 0x7A8794);
    // Balken je Versuch (bis 200 ms volle Höhe)
    for (i, z) in w.ping.iter().enumerate() {
        let x = 14 + i as i32 * 58;
        let (h, s, f) = match z {
            Some(ms) => (((*ms).min(200) as i32 * 90 / 200).max(3), format!("{ms}"), 0x3A7BD5),
            None => (90, "-".to_string(), 0xE0B0B0),
        };
        rechteck(x, 186 - h, 40, h, f);
        text(x + 20 - s.len() as i32 * 4, 190, &s, 0x202020);
    }
    if let Some((m, min, max, verlust)) = auswerten(&w.ping) {
        text(12, 210, &format!("{} {m} ms  min {min}  max {max}  {} {verlust} %", t("avg", "Mittel"), t("loss", "Verlust")), if verlust == 0 { 0x2E9E6F } else { 0xB03020 });
    }
}

fn geraete_zeichnen(w: &Werkzeug) {
    let z = kern::wlan::zustand();
    let kopf = match w.fortschritt {
        Some((i, n)) => format!("{} {i}/{n} ...", t("Searching", "Suche")),
        None => format!("{}: {}", t("Devices found", "Gefundene Geräte"), w.geraete.len()),
    };
    text(12, 48, &kopf, 0x202020);
    if let Some((i, n)) = w.fortschritt {
        rechteck(200, 50, 360, 12, 0xD0D6DE);
        rechteck(200, 50, 360 * i as i32 / n.max(1) as i32, 12, 0x3A7BD5);
    }
    let breite = if w.geraete.len() > ZEILEN { 562 } else { 602 };
    for (k, (ip, ms)) in w.geraete.iter().skip(w.oben).take(ZEILEN).enumerate() {
        let y = ZEILE_Y + k as i32 * ZEILE_H;
        sys::knopf(4 << 16 | (breite - 1) as u32, (y as u32) << 16 | (ZEILE_H - 3) as u32, K_GERAET + k as u32, 0xFFFFFF);
        let rolle = if *ip == z.ip && z.verbunden {
            t("this device", "dieses Gerät")
        } else if *ip == z.gateway && z.verbunden {
            t("router", "Router")
        } else {
            ""
        };
        text(14, y + 4, &ip_text(*ip), 0x202020);
        text(170, y + 4, &format!("{ms} ms"), 0x50606F);
        text(260, y + 4, rolle, 0x3A7BD5);
        text(breite - 100, y + 4, t("Ports >", "Ports >"), 0x7A8794);
    }
    if w.geraete.len() > ZEILEN {
        knopf(K_HOCH, (572, ZEILE_Y, 34, 74), 0xD8DDE4, "^", 0x202020);
        knopf(K_RUNTER, (572, ZEILE_Y + 80, 34, 74), 0xD8DDE4, "v", 0x202020);
    }
}

fn ports_zeichnen(w: &Werkzeug) {
    let ziel = w.ports_ip.map(ip_text).unwrap_or_else(|| w.ziel.clone());
    text(12, 48, &format!("{} {ziel}", t("Target:", "Ziel:")), 0x202020);
    for (i, (p, name, offen)) in w.ports.iter().enumerate() {
        let (x, y) = (12 + (i as i32 % 4) * 150, 70 + (i as i32 / 4) * 34);
        let (hg, s) = match offen {
            Some(true) => (0xCDEFD8, t("open", "offen")),
            Some(false) => (0xECEEF1, t("closed", "zu")),
            None => (0xFFFFFF, "..."),
        };
        rechteck(x, y, 144, 30, hg);
        text(x + 6, y + 7, &format!("{p} {name}"), 0x202020);
        text(x + 140 - s.chars().count() as i32 * 8, y + 7, s, if *offen == Some(true) { 0x1E7E4F } else { 0x7A8794 });
    }
}

fn zustand_zeichnen(w: &Werkzeug) {
    rechteck(0, 232, FW - 10, 20, 0xE8EAEE);
    if let Some((m, f)) = &w.meldung {
        text(6, 234, &m.chars().take(75).collect::<String>(), *f);
    }
    let offen: Vec<String> = w.ports.iter().filter(|p| p.2 == Some(true)).map(|p| p.0.to_string()).collect();
    // kurz halten (der Merker fasst nur wenige Zeichen): offene Ports zuerst
    ZULETZT.setzen(&format!(
        "Offen {}, Reiter {}, Ping {}/{}, Geräte {}, Ziel {}",
        offen.join(" "),
        w.reiter,
        w.ping.iter().flatten().count(),
        w.ping.len(),
        w.geraete.iter().map(|(ip, _)| ip_text(*ip)).collect::<Vec<_>>().join(" "),
        w.ziel
    ));
}

fn zeichnen(w: &Werkzeug) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xE8EAEE, 0, Some(t("Network tools", "Netzwerk-Werkzeuge")));
    let namen = ["Info", "Ping", t("Devices", "Geräte"), "Ports"];
    for (i, n) in namen.iter().enumerate() {
        let (x, y, b, h) = REITER;
        let an = w.reiter as usize == i;
        knopf(K_REITER + i as u32, (x + i as i32 * 108, y, b, h), if an { 0x3A7BD5 } else { 0xD8DDE4 }, n, if an { 0xFFFFFF } else { 0x202020 });
    }
    if matches!(w.reiter, 1 | 3) {
        knopf(K_ZIEL, ZIEL, 0xD8DDE4, t("Target", "Ziel"), 0x202020);
    }
    let start = match w.reiter {
        0 => t("Check", "Prüfen"),
        2 => t("Search", "Suchen"),
        _ => "Start",
    };
    knopf(K_START, START, 0x2E9E6F, start, 0xFFFFFF);
    match w.reiter {
        0 => info_zeichnen(w),
        1 => ping_zeichnen(w),
        2 => geraete_zeichnen(w),
        _ => ports_zeichnen(w),
    }
    zustand_zeichnen(w);
    sys::neuzeichnen(2);
}

/// Zwischendurch: Neuzeichnen und Kreuz (true = Programm beenden).
fn zwischendurch(w: &Werkzeug) -> bool {
    loop {
        match sys::pruefe_ereignis() {
            0 => return false,
            1 => zeichnen(w),
            2 => while sys::taste() & 0xFF != 1 {},
            3 => {
                if sys::knopf_id() >> 8 == 1 {
                    return true;
                }
            }
            _ => return false,
        }
    }
}

/// Ziel als IPv4 (Name über DNS).
fn aufloesen(ziel: &str) -> Result<[u8; 4], String> {
    if let Ok(a) = ziel.trim().parse::<Ipv4Addr>() {
        return Ok(a.octets());
    }
    match kern::netz::aufloesen(ziel.trim(), 80) {
        Ok(v) if !v.is_empty() => Ok(v[0].ip().octets()),
        _ => Err(format!("{} „{}“", t("Name not found:", "Name nicht gefunden:"), ziel.trim())),
    }
}

fn ping(w: &mut Werkzeug) -> bool {
    w.ping.clear();
    w.meldung = None;
    let ip = match aufloesen(&w.ziel) {
        Ok(ip) => ip,
        Err(e) => {
            w.meldung = Some((e, 0xB03020));
            return false;
        }
    };
    w.ping_ip = Some(ip);
    for _ in 0..10 {
        let a = versuch(ip, PRUEF_PORT.load(Ordering::Relaxed), Duration::from_millis(1000));
        w.ping.push(match a {
            Antwort::Offen(ms) | Antwort::Zu(ms) => Some(ms),
            Antwort::Still => None,
        });
        zeichnen(w);
        if zwischendurch(w) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    sys::debug_text(&format!("Netzwerk: Ping {} {:?}", ip_text(ip), auswerten(&w.ping)));
    false
}

fn geraete_suchen(w: &mut Werkzeug) -> bool {
    w.geraete.clear();
    w.oben = 0;
    w.meldung = None;
    let (start, anzahl) = match TEST_ANZAHL.load(Ordering::Relaxed) {
        0 => {
            let z = kern::wlan::zustand();
            if !z.verbunden {
                w.meldung = Some((t("Not connected to Wi-Fi", "Nicht mit einem WLAN verbunden").into(), 0xB03020));
                return false;
            }
            ([z.ip[0], z.ip[1], z.ip[2], 1], 254u32)
        }
        n => (TEST_START.load(Ordering::Relaxed).to_be_bytes(), n),
    };
    if !privat(start) {
        w.meldung = Some((t("Only for your own network", "Nur für das eigene Netz").into(), 0xB03020));
        return false;
    }
    let basis = u32::from_be_bytes(start);
    for i in 0..anzahl {
        let ip = (basis + i).to_be_bytes();
        if let Antwort::Offen(ms) | Antwort::Zu(ms) = versuch(ip, PRUEF_PORT.load(Ordering::Relaxed), Duration::from_millis(150)) {
            w.geraete.push((ip, ms));
        }
        if i % 8 == 7 || i + 1 == anzahl {
            w.fortschritt = Some((i + 1, anzahl));
            zeichnen(w);
            if zwischendurch(w) {
                return true;
            }
        }
    }
    w.fortschritt = None;
    sys::debug_text(&format!("Netzwerk: {} Geräte", w.geraete.len()));
    false
}

fn ports_pruefen(w: &mut Werkzeug) -> bool {
    w.meldung = None;
    let ip = match aufloesen(&w.ziel) {
        Ok(ip) => ip,
        Err(e) => {
            w.meldung = Some((e, 0xB03020));
            return false;
        }
    };
    if !privat(ip) {
        w.meldung = Some((t("Port check only in your own network", "Portprüfung nur im eigenen Netz").into(), 0xB03020));
        return false;
    }
    w.ports_ip = Some(ip);
    w.ports = PORTS.iter().map(|&(p, n)| (p, n, None)).collect();
    let zusatz = ZUSATZ_PORT.load(Ordering::Relaxed);
    if zusatz != 0 {
        w.ports.push((zusatz, "Test", None));
    }
    for i in 0..w.ports.len() {
        w.ports[i].2 = Some(matches!(versuch(ip, w.ports[i].0, Duration::from_millis(400)), Antwort::Offen(_)));
        zeichnen(w);
        if zwischendurch(w) {
            return true;
        }
    }
    false
}

/// Programm „netzwerk“ (Argument: Ziel, z. B. eine IP).
pub fn programm() {
    let z = kern::wlan::zustand();
    let arg = kern::argumente();
    let ziel = if !arg.trim().is_empty() {
        arg.trim().to_string()
    } else if z.verbunden {
        ip_text(z.gateway)
    } else {
        "192.168.1.1".into()
    };
    let mut w = Werkzeug { ziel, ..Default::default() };
    zeichnen(&w);
    loop {
        match sys::warte_ereignis() {
            1 => zeichnen(&w),
            2 => while sys::taste() & 0xFF != 1 {},
            3 => {
                let ende = match sys::knopf_id() >> 8 {
                    1 => true,
                    K_START => match w.reiter {
                        0 => {
                            w.internet = Some(match versuch([1, 1, 1, 1], 443, Duration::from_millis(3000)) {
                                Antwort::Offen(ms) => Some(ms),
                                _ => None,
                            });
                            false
                        }
                        1 => ping(&mut w),
                        2 => geraete_suchen(&mut w),
                        _ => ports_pruefen(&mut w),
                    },
                    K_ZIEL => {
                        if let Some(n) = crate::dateimanager::name_dialog(t("Target (name or IP)", "Ziel (Name oder IP)"), &w.ziel) {
                            w.ziel = n.trim().to_string();
                        }
                        false
                    }
                    K_HOCH => {
                        w.oben = w.oben.saturating_sub(ZEILEN - 1);
                        false
                    }
                    K_RUNTER => {
                        w.oben = (w.oben + ZEILEN - 1).min(w.geraete.len().saturating_sub(ZEILEN));
                        false
                    }
                    id if (K_GERAET..K_GERAET + ZEILEN as u32).contains(&id) => match w.geraete.get(w.oben + (id - K_GERAET) as usize) {
                        Some((ip, _)) => {
                            w.ziel = ip_text(*ip);
                            w.reiter = 3;
                            zeichnen(&w);
                            ports_pruefen(&mut w)
                        }
                        None => false,
                    },
                    id if (K_REITER..K_REITER + 4).contains(&id) => {
                        w.reiter = (id - K_REITER) as u8;
                        false
                    }
                    _ => false,
                };
                if ende {
                    return;
                }
                zeichnen(&w);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auswertung_und_privat() {
        assert_eq!(auswerten(&[]), None);
        assert_eq!(auswerten(&[Some(10), None, Some(30), Some(20)]), Some((20, 10, 30, 25)));
        assert_eq!(auswerten(&[None, None]), Some((0, 0, 0, 100)));
        assert!(privat([192, 168, 1, 7]) && privat([10, 0, 0, 1]) && privat([172, 20, 1, 1]) && privat([127, 0, 0, 1]) && privat([169, 254, 3, 4]));
        assert!(!privat([1, 1, 1, 1]) && !privat([172, 32, 0, 1]) && !privat([8, 8, 8, 8]));
    }
}
