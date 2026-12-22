//! Z61: Dateien über WLAN. Solange das Fenster offen ist, läuft ein kleiner
//! Webserver (Port 8080): ein Browser im selben WLAN (PC, Telefon) sieht die
//! Ordner der SD-Karte, lädt Dateien herunter und lädt neue hoch.
//!
//! Schutz: nur die SD-Karte (nie `/sys` mit den Einstellungen und
//! WLAN-Passwörtern), kein „..“ im Pfad, und jede Adresse enthält einen
//! zufälligen Schlüssel, der nur auf dem Bildschirm steht
//! (`http://IP:8080/schluessel/`) – andere Pfade bekommen 403. Löschen und
//! Überschreiben gibt es nicht: eine hochgeladene Datei mit vorhandenem
//! Namen bekommt „ (1)“ usw. Ein Abbruch beim Hochladen löscht den Rest.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use kern::sprache::t;
use kern::sys;
use kern::netz::{self, fehler::EWOULDBLOCK};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Instant;
use std::time::Duration;

pub const PORT: u16 = 8080;
pub const WURZEL: &str = "/sd0/1";
const FX: i32 = 40;
const FY: i32 = 10;
const FW: i32 = 560;
const FH: i32 = 290;
const BLOCK: usize = 16 * 1024;

/// Board-Testbuild (`ESP32OS_DATEISERVER_TEST`): fester Schlüssel
/// [`TEST_SCHLUESSEL`], damit ein Skript am PC die Adresse kennt.
pub static FESTER_SCHLUESSEL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
pub const TEST_SCHLUESSEL: &str = "esp32test";

/// Für Tests: anderer Port (0 = [`PORT`]).
pub static TEST_PORT: AtomicU32 = AtomicU32::new(0);
/// Für Tests: so tun, als wäre das WLAN mit dieser IPv4-Adresse verbunden
/// (0 = echtes WLAN).
pub static TEST_IP: AtomicU32 = AtomicU32::new(0);

/// Z70: Knopf „QR-Code“ / „Adresse“.
pub const QR_KNOPF: u32 = 3;

/// Lage des Stop-Knopfs im Fenster (Innenbereich; für Tests).
pub fn stopp_lage() -> (i32, i32, i32, i32) {
    (FW - 10 - 130, FH - 48 - 5 - 46, 120, 40)
}

/// Lage des QR-Knopfs im Fenster (Innenbereich).
pub fn qr_knopf_lage() -> (i32, i32, i32, i32) {
    (FW - 10 - 260, FH - 48 - 5 - 46, 120, 40)
}

/// Text rechts neben dem QR-Code (der samt Ruhezone höchstens 156 px breit
/// ist).
const QR_TEXT_X: i32 = 176;

/// Z70: Lage des QR-Codes im Fenster (x, y der linken oberen Ecke des
/// ersten Moduls, Modulgrösse) für `n` Module; 4 Module Ruhezone ringsum.
pub fn qr_lage(n: usize) -> (i32, i32, i32) {
    // Platz zwischen Überschrift (y 30) und Knöpfen (y 191)
    let s = (156 / (n as i32 + 8)).max(2);
    (12 + 4 * s, 30 + 4 * s, s)
}
static SCHLUESSEL: crate::Textmerker = crate::Textmerker::neu();
static STAND: crate::Textmerker = crate::Textmerker::neu();
/// Z66: laufende Übertragung („hoch 45 %“), leer ohne (für Tests).
static FORTSCHRITT: crate::Textmerker = crate::Textmerker::neu();

/// Z66: Stand der laufenden Übertragung („hoch 45 %“, „herunter 10 %“).
pub fn fortschritt() -> String {
    FORTSCHRITT.holen()
}

/// Für Tests: der Schlüssel der laufenden Sitzung („“ = kein Server).
pub fn schluessel() -> String {
    SCHLUESSEL.holen()
}

/// Für Tests: „Server an, Laden N, Hochladen M, zuletzt …“.
pub fn stand() -> String {
    STAND.holen()
}

/// Zufälliger Schlüssel (8 Zeichen a–z, 2–9; ohne 0/1/l/o zum Abtippen).
pub(crate) fn neuer_schluessel() -> String {
    use std::hash::{BuildHasher, Hasher};
    const ZEICHEN: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(sys::zeitzaehler());
    let mut z = h.finish();
    (0..8)
        .map(|_| {
            let c = ZEICHEN[(z % ZEICHEN.len() as u64) as usize] as char;
            z /= ZEICHEN.len() as u64;
            c
        })
        .collect()
}

/// `%XX` und `+` auflösen.
pub fn url_dekodieren(s: &str) -> String {
    let b = s.as_bytes();
    let mut v = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => v.push(b' '),
            b'%' if i + 2 < b.len() => match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("x"), 16) {
                Ok(x) => {
                    v.push(x);
                    i += 2;
                }
                Err(_) => v.push(b'%'),
            },
            c => v.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&v).into_owned()
}

pub fn url_kodieren(s: &str) -> String {
    let mut a = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            a.push(b as char);
        } else {
            a.push_str(&format!("%{b:02X}"));
        }
    }
    a
}

fn html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Relativer Pfad (unter der SD-Karte) → voller Pfad; `None` bei „..“,
/// „\“, „:“ oder Steuerzeichen.
pub fn pfad_sicher(rel: &str) -> Option<String> {
    let mut p = String::from(WURZEL);
    for teil in rel.split('/') {
        if teil.is_empty() || teil == "." {
            continue;
        }
        if teil == ".." || teil.contains(['\\', ':']) || teil.chars().any(char::is_control) {
            return None;
        }
        p.push('/');
        p.push_str(teil);
    }
    Some(p)
}

/// Dateiname beim Hochladen: ohne Pfad, ohne Steuerzeichen, höchstens 120
/// Zeichen; leer → None.
pub fn name_sicher(n: &str) -> Option<String> {
    let n = n.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let n: String = n.chars().filter(|c| !c.is_control() && *c != ':').take(120).collect();
    (!n.is_empty() && n != "." && n != "..").then_some(n)
}

/// Freier Name im Ordner: „a.txt“, „a (1).txt“, „a (2).txt“ …
fn frei(ordner: &str, name: &str) -> String {
    let da = |n: &str| kern::datei::info(&format!("{ordner}/{n}"), &mut [0u8; 40]) == kern::datei::OK;
    if !da(name) {
        return name.to_string();
    }
    let (stamm, endung) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (1..1000).map(|i| format!("{stamm} ({i}){endung}")).find(|n| !da(n)).unwrap_or_else(|| format!("{stamm} (neu){endung}"))
}

fn groesse_text(b: u64) -> String {
    match b {
        0..1024 => format!("{b} B"),
        1024..1_048_576 => format!("{:.1} KB", b as f64 / 1024.0),
        _ => format!("{:.1} MB", b as f64 / 1_048_576.0),
    }
}

/// Liste eines Ordners als Seite.
fn seite(rel: &str, eintraege: &[crate::dateimanager::Eintrag]) -> String {
    let rel = rel.trim_matches('/');
    let mut s = String::from(
        "<!doctype html><html><head><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\"><title>ESP32-OS</title>\
<style>body{font-family:sans-serif;margin:16px auto;max-width:820px;padding:0 12px;color:#222}h1{font-size:22px}ul{padding:0}li{list-style:none;padding:9px 4px;border-bottom:1px solid #ddd}\
a{color:#1a56b0;text-decoration:none}.g{color:#888;float:right}.b{background:#f2f4f7;padding:12px;border-radius:8px;margin-top:18px}</style></head><body>",
    );
    s.push_str(&format!("<h1>ESP32-OS &ndash; {}</h1><p>/{}</p><ul>", t("SD card", "SD-Karte"), html(rel)));
    if !rel.is_empty() {
        let oben = rel.rsplit_once('/').map_or("", |(a, _)| a);
        s.push_str(&format!("<li><a href=\"?d={}\">&#8593; ..</a></li>", url_kodieren(oben)));
    }
    for e in eintraege {
        let voll = if rel.is_empty() { e.name.clone() } else { format!("{rel}/{}", e.name) };
        if e.ordner {
            s.push_str(&format!("<li>&#128193; <a href=\"?d={}\">{}</a></li>", url_kodieren(&voll), html(&e.name)));
        } else {
            s.push_str(&format!("<li>&#128196; <a href=\"f?p={}\">{}</a><span class=g>{}</span></li>", url_kodieren(&voll), html(&e.name), groesse_text(e.groesse)));
        }
    }
    if eintraege.is_empty() {
        s.push_str(&format!("<li>{}</li>", t("(empty folder)", "(leerer Ordner)")));
    }
    s.push_str(&format!(
        "</ul><div class=b><b>{}</b><br><br><input type=file id=f multiple> <button id=b onclick=hoch()>{}</button>\
<progress id=p max=100 value=0 style=\"width:100%;display:none;margin-top:10px\"></progress><p id=s></p></div>\
<script>const D={};function put(x,i,n,p,s){{return new Promise(ok=>{{const q=new XMLHttpRequest(),t0=Date.now();\
q.open('PUT','u?d='+encodeURIComponent(D)+'&n='+encodeURIComponent(x.name));\
q.upload.onprogress=e=>{{if(!e.lengthComputable||!e.total)return;const v=Math.floor(e.loaded*100/e.total),k=e.loaded/1024/Math.max(.001,(Date.now()-t0)/1000);\
p.value=v;s.textContent='{} '+i+'/'+n+': '+x.name+' - '+v+' % ('+Math.round(k)+' KB/s)'}};\
q.onload=()=>ok(q.status);q.onerror=()=>ok(0);q.send(x)}})}}\
async function hoch(){{const f=document.getElementById('f').files,s=document.getElementById('s'),p=document.getElementById('p');if(!f.length)return;p.style.display='block';\
document.getElementById('b').disabled=true;\
for(let i=0;i<f.length;i++){{const x=f[i];p.value=0;s.textContent='{} '+(i+1)+'/'+f.length+': '+x.name;const st=await put(x,i+1,f.length,p,s);\
if(st<200||st>299){{s.textContent='{} '+x.name+' ('+st+')';document.getElementById('b').disabled=false;return}}}}location.reload()}}</script></body></html>",
        t("Upload to this folder", "In diesen Ordner hochladen"),
        t("Upload", "Hochladen"),
        json_text(rel),
        t("File", "Datei"),
        t("File", "Datei"),
        t("Error:", "Fehler:"),
    ));
    s
}

fn json_text(s: &str) -> String {
    let mut a = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                a.push('\\');
                a.push(c);
            }
            '<' => a.push_str("\\u003c"),
            c if (c as u32) < 0x20 => a.push_str(&format!("\\u{:04x}", c as u32)),
            c => a.push(c),
        }
    }
    a.push('"');
    a
}

/// Wert `name` aus der Abfrage (`a=1&b=2`).
fn abfrage(q: &str, name: &str) -> Option<String> {
    q.split('&').find_map(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        (k == name).then(|| url_dekodieren(v))
    })
}

#[derive(Default)]
struct Zustand {
    /// Z70: QR-Code statt Adresse zeigen
    qr: bool,
    laden: u32,
    hoch: u32,
    zuletzt: String,
    fehler: Option<String>,
}

/// Frist für den ganzen Anfragekopf (langsame Gegenstellen halten sonst
/// das Fenster fest; Review Z61).
const KOPF_FRIST: Duration = Duration::from_secs(10);
/// Frist ohne Fortschritt beim Senden und Empfangen.
const STILL_FRIST: Duration = Duration::from_secs(15);

/// Eine angenommene Verbindung über die Socket-Schicht des Kerns (das
/// Programmende schliesst sie auch beim Zwangsbeenden). Gewartet wird in
/// kurzen Schritten; dazwischen wirken „Beenden“ und das Schliessen des
/// Fensters sofort, auch mitten in einer Übertragung.
pub(crate) struct Verbindung {
    pub(crate) nr: u32,
    /// „Beenden“ oder Fenster zu während der Übertragung.
    pub(crate) stopp: bool,
    /// „QR-Code“/„Adresse“ während der Übertragung: wirkt danach.
    umschalten: bool,
    /// Das Fenster wollte während der Übertragung neu gezeichnet werden.
    pub(crate) neu: bool,
    /// Letzter Blick auf die Fensterereignisse.
    geschaut: Instant,
}

impl Verbindung {
    pub(crate) fn neu(nr: u32) -> Self {
        Verbindung { nr, stopp: false, umschalten: false, neu: false, geschaut: Instant::now() }
    }

    /// Kurz warten (1 ms, damit volle Sendepuffer die Rate nicht drücken)
    /// und alle 50 ms die Fensterereignisse ansehen; true = abbrechen.
    fn warten(&mut self) -> bool {
        std::thread::sleep(Duration::from_millis(1));
        if self.geschaut.elapsed() >= Duration::from_millis(50) {
            self.geschaut = Instant::now();
            let mut e = sys::pruefe_ereignis();
            if e == 1 {
                // Neuzeichnen steht an und verdeckte „Beenden“, bis es
                // erledigt ist – das geschieht nach der Übertragung, die
                // Knöpfe zählen aber sofort
                self.neu = true;
                let m = sys::maske(0x06);
                e = sys::pruefe_ereignis();
                sys::maske(m);
            }
            match e {
                2 => while sys::taste() & 0xFF != 1 {},
                3 => match sys::knopf_id() >> 8 {
                    1 | 2 => self.stopp = true,
                    QR_KNOPF => self.umschalten = !self.umschalten,
                    _ => {}
                },
                _ => {}
            }
        }
        self.stopp
    }

    /// Lesen bis zur Frist; None = Fehler, Abbruch oder Zeit um, Some(0) =
    /// Gegenstelle hat geschlossen.
    fn lesen(&mut self, puffer: &mut [u8], frist: Instant) -> Option<usize> {
        loop {
            match netz::empfangen(self.nr, puffer, netz::MSG_DONTWAIT) {
                Ok(n) => return Some(n),
                Err(EWOULDBLOCK) => {
                    if Instant::now() > frist || self.warten() {
                        return None;
                    }
                }
                Err(_) => return None,
            }
        }
    }

    /// Alles schreiben; false = Fehler, Abbruch oder 15 s ohne Fortschritt.
    pub(crate) fn schreiben(&mut self, daten: &[u8]) -> bool {
        let mut n = 0;
        let mut frist = Instant::now() + STILL_FRIST;
        while n < daten.len() {
            match netz::senden(self.nr, &daten[n..], netz::MSG_DONTWAIT) {
                Ok(k) if k > 0 => {
                    n += k;
                    frist = Instant::now() + STILL_FRIST;
                }
                Ok(_) | Err(EWOULDBLOCK) => {
                    if Instant::now() > frist || self.warten() {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
        true
    }
}

/// Z66: Fortschritt einer Übertragung im Fenster (alle 200 ms neu).
struct Fortschritt {
    name: String,
    gesamt: u64,
    hoch: bool,
    /// neben dem QR-Code statt unter der Adresse
    qr: bool,
    start: Instant,
    gezeigt: Option<Instant>,
}

impl Fortschritt {
    fn neu(name: &str, gesamt: u64, hoch: bool, qr: bool) -> Self {
        let mut f = Fortschritt { name: name.to_string(), gesamt, hoch, qr, start: Instant::now(), gezeigt: None };
        f.zeigen(0);
        f
    }

    fn zeigen(&mut self, pos: u64) {
        let fertig = pos >= self.gesamt;
        if !fertig && self.gezeigt.is_some_and(|g| g.elapsed() < Duration::from_millis(200)) {
            return;
        }
        self.gezeigt = Some(Instant::now());
        // (wächst eine Datei beim Senden, bleibt es bei 100 %)
        let prozent = if self.gesamt == 0 { 100 } else { (pos.min(self.gesamt) * 100 / self.gesamt) as u32 };
        let richtung = if self.hoch { "hoch" } else { "herunter" };
        FORTSCHRITT.setzen(&format!("{richtung} {prozent} %"));
        let iw = FW - 10;
        let s = self.start.elapsed().as_secs_f64().max(0.001);
        let tempo = (pos as f64 / 1024.0 / s) as u64;
        // Feld über den Zählern, endet über den Knöpfen (y 191) und lässt
        // den QR-Code frei; wird nach der Übertragung neu gezeichnet
        let (x, y) = if self.qr { (QR_TEXT_X, 92) } else { (12, 134) };
        let bw = iw - 12 - x;
        sys::rechteck(((x - 4) as u32) << 16 | (bw + 8) as u32, (y as u32) << 16 | (188 - y) as u32, 0xF4F5F7);
        let was = if self.hoch { t("Receiving:", "Empfange:") } else { t("Sending:", "Sende:") };
        text(x, y, &format!("{was} {}", self.name).chars().take((bw / 8) as usize).collect::<String>(), 0x202020, 1);
        let balken = ((y + 18) as u32) << 16 | 14;
        sys::rechteck((x as u32) << 16 | bw as u32, balken, 0xD8DDE4);
        let voll = (i64::from(bw) * i64::from(prozent) / 100) as u32;
        if voll > 0 {
            sys::rechteck((x as u32) << 16 | voll, balken, 0x2A6FDB);
        }
        text(x, y + 35, &format!("{prozent} %  -  {} / {}  -  {tempo} KB/s", groesse_text(pos), groesse_text(self.gesamt)), 0x404A58, 1);
    }
}

impl Drop for Fortschritt {
    fn drop(&mut self) {
        FORTSCHRITT.setzen("");
    }
}

impl Drop for Verbindung {
    fn drop(&mut self) {
        let _ = netz::schliessen(self.nr);
    }
}

/// Kopf einer Anfrage lesen (bis 8 KB, bis zur Frist): (Kopf, was danach
/// schon im Puffer lag). None = Verbindung zu, zu langsam oder zu lang.
pub(crate) fn kopf_holen(s: &mut Verbindung, frist: Instant) -> Option<(String, Vec<u8>)> {
    let mut kopf = Vec::with_capacity(1024);
    let mut b = [0u8; 1024];
    let ende = loop {
        match s.lesen(&mut b, frist) {
            None | Some(0) => return None,
            Some(n) => kopf.extend_from_slice(&b[..n]),
        }
        if let Some(i) = kopf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if kopf.len() > 8192 {
            antwort(s, "431 Request Header Fields Too Large", "text/plain", b"");
            return None;
        }
    };
    let rest = kopf.split_off(ende);
    Some((String::from_utf8_lossy(&kopf).into_owned(), rest))
}

/// Eigene IPv4-Adresse, wenn das WLAN verbunden ist.
pub(crate) fn eigene_adresse() -> Option<String> {
    if let ip @ 1.. = TEST_IP.load(Relaxed) {
        return Some(Ipv4Addr::from(ip).to_string());
    }
    let w = kern::wlan::zustand();
    w.verbunden.then(|| Ipv4Addr::from(w.ip).to_string())
}

pub(crate) fn antwort(s: &mut Verbindung, status: &str, typ: &str, inhalt: &[u8]) {
    let kopf = format!("HTTP/1.1 {status}\r\nContent-Type: {typ}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n", inhalt.len());
    let _ = s.schreiben(kopf.as_bytes()) && s.schreiben(inhalt);
}

/// Eine Anfrage bearbeiten (Verbindung danach zu).
fn bearbeiten(s: &mut Verbindung, schluessel: &str, z: &mut Zustand) {
    // was nach dem Kopf schon da ist, gehört zum Inhalt
    let Some((kopf, rest)) = kopf_holen(s, Instant::now() + KOPF_FRIST) else { return };
    let mut zeilen = kopf.lines();
    let erste = zeilen.next().unwrap_or("");
    let mut teile = erste.split(' ');
    let (methode, ziel) = (teile.next().unwrap_or(""), teile.next().unwrap_or(""));
    let laenge: Option<u64> = zeilen.find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok()).flatten()
    });
    let (pfad, q) = ziel.split_once('?').unwrap_or((ziel, ""));
    let basis = format!("/{schluessel}");
    // Schlüssel prüfen: alles andere ist verboten
    let Some(rest_pfad) = pfad.strip_prefix(&basis) else {
        antwort(s, "403 Forbidden", "text/plain; charset=utf-8", t("Wrong address - see the screen of the device", "Falsche Adresse - siehe Bildschirm des Geräts").as_bytes());
        return;
    };
    match (methode, rest_pfad) {
        ("GET", "") => {
            let kopf = format!("HTTP/1.1 301 Moved Permanently\r\nLocation: {basis}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = s.schreiben(kopf.as_bytes());
        }
        ("GET", "/") => {
            let rel = abfrage(q, "d").unwrap_or_default();
            let Some(voll) = pfad_sicher(&rel) else {
                antwort(s, "400 Bad Request", "text/plain", b"path");
                return;
            };
            match crate::dateimanager::lesen(&voll) {
                Ok(e) => antwort(s, "200 OK", "text/html; charset=utf-8", seite(&rel, &e).as_bytes()),
                Err(_) => antwort(s, "404 Not Found", "text/plain; charset=utf-8", t("Folder not found (SD card inserted?)", "Ordner nicht gefunden (SD-Karte drin?)").as_bytes()),
            }
        }
        ("GET", "/f") => {
            let rel = abfrage(q, "p").unwrap_or_default();
            let Some(voll) = pfad_sicher(&rel).filter(|_| !rel.trim_matches('/').is_empty()) else {
                antwort(s, "400 Bad Request", "text/plain", b"path");
                return;
            };
            senden(s, &voll, z);
        }
        ("PUT", "/u") => {
            let (Some(ordner), Some(name)) = (abfrage(q, "d").and_then(|d| pfad_sicher(&d)), abfrage(q, "n").and_then(|n| name_sicher(&n))) else {
                antwort(s, "400 Bad Request", "text/plain", b"name");
                return;
            };
            let Some(laenge) = laenge else {
                antwort(s, "411 Length Required", "text/plain", b"");
                return;
            };
            empfangen(s, &ordner, &name, laenge, rest, z);
        }
        _ => antwort(s, "404 Not Found", "text/plain", b""),
    }
}

/// Datei zum Herunterladen schicken.
fn senden(s: &mut Verbindung, voll: &str, z: &mut Zustand) {
    let mut bdfe = [0u8; 40];
    if kern::datei::info(voll, &mut bdfe) != kern::datei::OK || bdfe[0] & 0x10 != 0 {
        antwort(s, "404 Not Found", "text/plain", b"");
        return;
    }
    let groesse = u64::from_le_bytes(bdfe[32..40].try_into().unwrap_or([0; 8]));
    let name = voll.rsplit('/').next().unwrap_or("datei");
    let kopf = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {groesse}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nConnection: close\r\n\r\n",
        url_kodieren(name).replace('/', "%2F")
    );
    if !s.schreiben(kopf.as_bytes()) {
        return;
    }
    let mut puffer = vec![0u8; BLOCK];
    let mut pos = 0u64;
    let mut fs = Fortschritt::neu(name, groesse, false, z.qr);
    while pos < groesse {
        let (c, n) = kern::datei::lesen(voll, pos, &mut puffer);
        if (c != kern::datei::OK && c != kern::datei::EOF) || n == 0 || !s.schreiben(&puffer[..n as usize]) {
            break;
        }
        pos += u64::from(n);
        fs.zeigen(pos);
    }
    // Lesefehler oder Abbruch: nicht als gesendet zählen (Review Z61)
    if pos < groesse {
        z.fehler = Some(format!("{} {name}", t("Download aborted:", "Herunterladen abgebrochen:")));
        sys::debug_text(&format!("Dateiserver: Herunterladen abgebrochen {voll} ({pos}/{groesse} B)"));
        return;
    }
    z.laden += 1;
    z.zuletzt = format!("{} {name}", t("Sent:", "Gesendet:"));
    z.fehler = None;
    sys::debug_text(&format!("Dateiserver: gesendet {voll} ({groesse} B)"));
}

/// Hochgeladene Datei schreiben (`laenge` Bytes; `anfang` schon gelesen).
fn empfangen(s: &mut Verbindung, ordner: &str, name: &str, laenge: u64, anfang: Vec<u8>, z: &mut Zustand) {
    let mut bdfe = [0u8; 40];
    if kern::datei::info(ordner, &mut bdfe) != kern::datei::OK || bdfe[0] & 0x10 == 0 {
        antwort(s, "404 Not Found", "text/plain", b"folder");
        return;
    }
    let name = frei(ordner, name);
    let ziel = format!("{ordner}/{name}");
    let (c, _) = kern::datei::erstellen(&ziel, &[]);
    if c != kern::datei::OK {
        antwort(s, "500 Internal Server Error", "text/plain", b"create");
        return;
    }
    let mut pos = 0u64;
    let mut puffer = anfang;
    puffer.truncate(laenge as usize);
    let mut block = vec![0u8; BLOCK];
    let mut fs = Fortschritt::neu(&name, laenge, true, z.qr);
    let ok = loop {
        if !puffer.is_empty() {
            let (c, n) = kern::datei::schreiben(&ziel, pos, &puffer);
            if c != kern::datei::OK || n as usize != puffer.len() {
                break false;
            }
            pos += u64::from(n);
            puffer.clear();
            fs.zeigen(pos);
        }
        if pos >= laenge {
            break true;
        }
        let soll = (laenge - pos).min(BLOCK as u64) as usize;
        match s.lesen(&mut block[..soll], Instant::now() + STILL_FRIST) {
            None | Some(0) => break false,
            Some(n) => puffer.extend_from_slice(&block[..n]),
        }
    };
    if ok {
        antwort(s, "200 OK", "text/plain", b"ok");
        z.hoch += 1;
        z.zuletzt = format!("{} {name}", t("Received:", "Empfangen:"));
        z.fehler = None;
        sys::debug_text(&format!("Dateiserver: empfangen {ziel} ({laenge} B)"));
    } else {
        // halbe Datei nicht liegen lassen
        let _ = kern::datei::loeschen(&ziel);
        antwort(s, "500 Internal Server Error", "text/plain", b"write");
        z.fehler = Some(format!("{} {name}", t("Upload aborted:", "Hochladen abgebrochen:")));
        sys::debug_text(&format!("Dateiserver: Hochladen abgebrochen {ziel} ({pos}/{laenge} B)"));
    }
}

fn text(x: i32, y: i32, s: &str, farbe: u32, mal: u32) {
    let f = 0x3000_0000 | (mal.clamp(1, 8) - 1) << 24;
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, f | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn zeichnen(adresse: Option<&str>, port: u16, schluessel: &str, z: &Zustand, sd: bool, fehler_start: Option<&str>) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xF4F5F7, 0, Some(t("Files over Wi-Fi", "Dateien über WLAN")));
    let iw = FW - 10;
    if let Some(f) = fehler_start {
        text(12, 12, f, 0xB03030, 1);
    } else {
        text(12, 8, t("Open this address in a browser (PC or phone,", "Diese Adresse im Browser öffnen (PC oder Telefon,"), 0x303030, 1);
        text(12, 26, t("same Wi-Fi):", "im selben WLAN):"), 0x303030, 1);
        let url = match adresse {
            Some(ip) => format!("http://{ip}:{port}/{schluessel}/"),
            None => t("(not connected to Wi-Fi)", "(nicht mit WLAN verbunden)").to_string(),
        };
        // Z70: QR-Code zum Scannen mit der Handy-Kamera
        if adresse.is_some() && z.qr && let Some(q) = crate::qr::kodieren(&url) {
            sys::rechteck(8 << 16 | (iw - 16) as u32, 0 << 16 | 190, 0xF4F5F7);
            text(12, 8, t("Scan with the phone camera (same Wi-Fi):", "Mit der Handy-Kamera scannen (selbes WLAN):"), 0x303030, 1);
            let (x0, y0, s) = qr_lage(q.groesse);
            let rand = 4 * s;
            let seite = q.groesse as i32 * s + 2 * rand;
            sys::bild(&q.bild(s as usize), (seite as u32) << 16 | seite as u32, ((x0 - rand) as u32) << 16 | (y0 - rand) as u32);
            let tx = QR_TEXT_X;
            text(tx, 40, t("Or type in the browser:", "Oder im Browser eingeben:"), 0x505A68, 1);
            text(tx, 60, &url, 0x1A4A8A, 1);
            text(tx, 92, &format!("{} {}", t("Downloads:", "Heruntergeladen:"), z.laden), 0x202020, 1);
            text(tx, 112, &format!("{} {}", t("Uploads:", "Hochgeladen:"), z.hoch), 0x202020, 1);
            if let Some(f) = &z.fehler {
                text(tx, 140, &f.chars().take(40).collect::<String>(), 0xB03030, 1);
            } else if !z.zuletzt.is_empty() {
                text(tx, 140, &z.zuletzt.chars().take(40).collect::<String>(), 0x206030, 1);
            }
            let (kx, ky, kw, kh) = qr_knopf_lage();
            crate::shell::knopf_mit_text(QR_KNOPF, kx, ky, kw, kh, 0xD8DDE4, t("Address", "Adresse"), 0);
            let (kx, ky, kw, kh) = stopp_lage();
            crate::shell::knopf_mit_text(2, kx, ky, kw, kh, 0xD8DDE4, t("Stop", "Beenden"), 0);
            sys::neuzeichnen(2);
            return;
        }
        // gross, wenn es passt (16 px je Zeichen)
        let mal = if url.chars().count() as i32 * 16 <= iw - 24 { 2 } else { 1 };
        sys::rechteck(8 << 16 | (iw - 16) as u32, 50 << 16 | 48, 0xFFFFFF);
        text(16, if mal == 2 { 58 } else { 66 }, &url, 0x1A4A8A, mal);
        let (ok, farbe) = if sd { (t("Access: SD card only. Stops when this window closes.", "Zugriff: nur SD-Karte. Endet mit diesem Fenster."), 0x505A68) } else { (t("No SD card - nothing to share.", "Keine SD-Karte - nichts freizugeben."), 0xB03030) };
        text(12, 110, ok, farbe, 1);
        text(12, 140, &format!("{} {}    {} {}", t("Downloads:", "Heruntergeladen:"), z.laden, t("Uploads:", "Hochgeladen:"), z.hoch), 0x202020, 1);
        // das letzte Ergebnis (weiter unten läge es unter den Knöpfen)
        if let Some(f) = &z.fehler {
            text(12, 162, &f.chars().take(64).collect::<String>(), 0xB03030, 1);
        } else if !z.zuletzt.is_empty() {
            text(12, 162, &z.zuletzt.chars().take(64).collect::<String>(), 0x206030, 1);
        }
    }
    if adresse.is_some() && fehler_start.is_none() {
        let (kx, ky, kw, kh) = qr_knopf_lage();
        crate::shell::knopf_mit_text(QR_KNOPF, kx, ky, kw, kh, 0xD8DDE4, t("QR code", "QR-Code"), 0);
    }
    let (kx, ky, kw, kh) = stopp_lage();
    crate::shell::knopf_mit_text(2, kx, ky, kw, kh, 0xD8DDE4, t("Stop", "Beenden"), 0);
    sys::neuzeichnen(2);
}

/// Programm „dateiserver“.
pub fn programm() {
    let port = match TEST_PORT.load(Relaxed) {
        0 => PORT,
        p => p as u16,
    };
    let schluessel = if FESTER_SCHLUESSEL.load(Relaxed) { TEST_SCHLUESSEL.to_string() } else { neuer_schluessel() };
    // Socket-Schicht des Kerns: das Programmende schliesst den Lauscher
    // auch beim Zwangsbeenden (Review Z61)
    let lauscher = netz::oeffnen(netz::AF_INET4, netz::SOCK_STREAM | netz::SO_NONBLOCK, netz::IPPROTO_TCP).and_then(|nr| {
        let r = netz::binden(nr, SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port)).and_then(|_| netz::lauschen(nr, 4));
        if r.is_err() {
            let _ = netz::schliessen(nr);
        }
        r.map(|_| nr)
    });
    let mut z = Zustand::default();
    let sd = crate::dateimanager::lesen(WURZEL).is_ok();
    let adresse = eigene_adresse;
    let fehler_start = lauscher.as_ref().err().map(|&e| {
        let grund = if e == netz::fehler::EADDRINUSE { t("port 8080 is in use", "Port 8080 ist belegt").to_string() } else { format!("{} {e}", t("error", "Fehler")) };
        format!("{} {grund}", t("Server could not start:", "Server startet nicht:"))
    });
    if lauscher.is_ok() {
        SCHLUESSEL.setzen(&schluessel);
    }
    let melden = |z: &Zustand| STAND.setzen(&format!("Server {}, Laden {}, Hochladen {}, {}", if SCHLUESSEL.holen().is_empty() { "aus" } else { "an" }, z.laden, z.hoch, z.zuletzt));
    melden(&z);
    sys::debug_text(&format!("Dateiserver: Port {port}, SD {sd}, {:?}", fehler_start));
    let mut ip_vorher = adresse();
    loop {
        match sys::warte_ereignis_max(20) {
            1 => zeichnen(adresse().as_deref(), port, &schluessel, &z, sd, fehler_start.as_deref()),
            2 => while sys::taste() & 0xFF != 1 {},
            3 => {
                let id = sys::knopf_id() >> 8;
                if id == QR_KNOPF {
                    z.qr = !z.qr;
                    zeichnen(adresse().as_deref(), port, &schluessel, &z, sd, fehler_start.as_deref());
                } else if matches!(id, 1 | 2) {
                    if let Ok(l) = lauscher {
                        let _ = netz::schliessen(l);
                    }
                    SCHLUESSEL.setzen("");
                    return;
                }
            }
            _ => {}
        }
        // WLAN kam oder ging: Adresse neu zeigen
        let ip = adresse();
        if ip != ip_vorher {
            ip_vorher = ip;
            zeichnen(ip_vorher.as_deref(), port, &schluessel, &z, sd, fehler_start.as_deref());
        }
        let Ok(l) = lauscher else { continue };
        if let Ok((nr, _)) = netz::annehmen(l) {
            let mut v = Verbindung::neu(nr);
            bearbeiten(&mut v, &schluessel, &mut z);
            let stopp = v.stopp;
            z.qr ^= v.umschalten;
            drop(v);
            if stopp {
                // „Beenden“ während einer Übertragung
                let _ = netz::schliessen(l);
                SCHLUESSEL.setzen("");
                return;
            }
            melden(&z);
            zeichnen(ip_vorher.as_deref(), port, &schluessel, &z, sd, fehler_start.as_deref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfade_namen_kodierung() {
        assert_eq!(pfad_sicher(""), Some("/sd0/1".into()));
        assert_eq!(pfad_sicher("/Musik//a b/"), Some("/sd0/1/Musik/a b".into()));
        assert_eq!(pfad_sicher("a/../../sys"), None);
        assert_eq!(pfad_sicher("a\\b"), None);
        assert_eq!(pfad_sicher("c:"), None);
        assert_eq!(name_sicher("C:\\Users\\x\\Bild 1.png"), Some("Bild 1.png".into()));
        assert_eq!(name_sicher("../.."), None);
        assert_eq!(name_sicher("  "), None);
        assert_eq!(url_dekodieren("a%20b+c%C3%BC%2"), "a b cü%2");
        assert_eq!(url_dekodieren("%zz"), "%zz");
        assert_eq!(url_kodieren("Mein Ordner/ä&b"), "Mein%20Ordner/%C3%A4%26b");
        assert_eq!(url_dekodieren(&url_kodieren("x y/ü?&=#")), "x y/ü?&=#");
        assert_eq!(abfrage("d=a%2Fb&n=x", "d"), Some("a/b".into()));
        assert_eq!(abfrage("d=a", "n"), None);
        assert_eq!(json_text("a\"</script>"), "\"a\\\"\\u003c/script>\"");
        assert_eq!(html("<a href='x'>&"), "&lt;a href=&#39;x&#39;&gt;&amp;");
        let k = neuer_schluessel();
        assert_eq!(k.len(), 8);
        assert!(k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
        assert_eq!(groesse_text(1536), "1.5 KB");
    }
}
