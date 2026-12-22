//! Z51: Sperrbildschirm mit Always-on-Anzeige und PIN.
//!
//! Ist die Sperre an (Einstellungen → Energie), legt sich beim Abschalten
//! des Bildschirms (Schoner der Firmware) das Programm `@sperre` über alles.
//! Mit „Always-on“ bleibt das Licht stark gedimmt an und zeigt Uhr, Datum,
//! Akku und Wecker auf Schwarz; die Uhr wandert jede Minute ein Stück (das
//! Bild steht nicht stundenlang still). Die erste Berührung weckt nur (die
//! Firmware gibt sie nicht weiter), dann entsperrt ein Wisch oder der Knopf
//! „Entsperren“ – mit PIN über ein Ziffernfeld. Die PIN steht nur als
//! Prüfsumme in der Konfiguration; sie schützt vor neugierigen Fingern,
//! nicht vor jemandem, der die Speicherkarte oder den Flash ausliest.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};
use kern::sprache::t;
use crate::sperrbild as sb;
use kern::grafik::Puffer;
use kern::sys;

/// Einstellungen: Bit 0 = Sperrbildschirm, Bit 1 = Always-on.
pub static MODUS: AtomicU8 = AtomicU8::new(0);
pub const SPERRE_AN: u8 = 1;
pub const ALWAYS_ON: u8 = 2;
/// Z79: Always-on zeigt Fotos statt Schwarz (Bilderrahmen).
pub const FOTOS: u8 = 4;
/// Prüfsumme der PIN (0 = keine PIN).
pub static PIN: AtomicU32 = AtomicU32::new(0);

/// Z67: sperren nach so vielen Sekunden ohne Berührung (wie Windows; der
/// Bildschirm bleibt an). Gesperrt wird ausserdem, wenn der Bildschirm
/// ausgeht.
pub static SPERREN_NACH: AtomicU32 = AtomicU32::new(300);

/// Der Sperrbildschirm liegt gerade über allem.
pub static GESPERRT: AtomicBool = AtomicBool::new(false);
/// Die Firmware hat den Bildschirm abgeschaltet bzw. gedimmt (Schoner).
pub static SCHONER: AtomicBool = AtomicBool::new(false);
/// Ruhezustand: das Panel schläft (von der Firmware gesetzt).
pub static SCHLAEFT: AtomicBool = AtomicBool::new(false);

/// Prüfsumme einer PIN (FNV-1a über einen festen Vorsatz und die Ziffern;
/// nie 0).
pub fn pin_pruefsumme(pin: &str) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for b in "esp32os-pin:".bytes().chain(pin.bytes()) {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    h.max(1)
}

/// Gültige PIN: 4 bis 8 Ziffern.
pub fn pin_gueltig(pin: &str) -> bool {
    (4..=8).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Die Firmware meldet den Schoner (Licht aus/gedimmt bzw. wieder an).
/// Mit Sperre an: beim Abschalten sperren (`@sperre` starten). Das
/// Sperrbild zeichnet sofort neu (Always-on ↔ wach).
pub fn schoner_meldung(an: bool) {
    SCHONER.store(an, Relaxed);
    if an && MODUS.load(Relaxed) & SPERRE_AN != 0 {
        sperren();
    }
    kern::fenster::wecken();
}

/// Z67: letzter Sperrversuch nach Leerlauf (Sekunden ohne Eingabe; nur
/// ein Versuch je Leerlauf-Phase, damit ein fehlgeschlagener Start nicht
/// jedes Bild wiederholt wird).
static LEERLAUF_VERSUCH: AtomicU32 = AtomicU32::new(u32::MAX);

/// Z67: die Firmware meldet die Sekunden ohne Eingabe (jedes Bild).
pub fn leerlauf(sekunden: u32) {
    let nach = SPERREN_NACH.load(Relaxed);
    let versuch = LEERLAUF_VERSUCH.load(Relaxed);
    if sekunden < versuch.min(nach) {
        // neue Phase (Eingabe dazwischen): wieder erlauben
        LEERLAUF_VERSUCH.store(u32::MAX, Relaxed);
    }
    if MODUS.load(Relaxed) & SPERRE_AN == 0 || nach == 0 || sekunden < nach || LEERLAUF_VERSUCH.load(Relaxed) != u32::MAX {
        return;
    }
    // GESPERRT allein reicht nicht: endete `@sperre` ohne Entsperren
    // (Absturz), sperrt `sperren()` neu
    if GESPERRT.load(Relaxed) && sperre_laeuft() {
        return;
    }
    LEERLAUF_VERSUCH.store(sekunden, Relaxed);
    sys::debug_text(&format!("Sperre: {sekunden} s ohne Berührung – gesperrt"));
    sperren();
}

/// Läuft `@sperre`?
fn sperre_laeuft() -> bool {
    kern::liste().iter().any(|p| p.name == "@sperre" && !p.endet)
}

/// Jetzt sperren (auch ohne Schoner, z. B. beim Start mit PIN). Endete
/// `@sperre` ohne Entsperren (z. B. Absturz), gilt die alte Sperre nicht.
pub fn sperren() {
    if GESPERRT.load(Relaxed) && sperre_laeuft() {
        return;
    }
    GESPERRT.store(true, Relaxed);
    if let Err(e) = kern::starte_name("@sperre") {
        GESPERRT.store(false, Relaxed);
        sys::debug_text(&format!("Sperre: Start fehlgeschlagen ({e:?})"));
    }
}

/// Beim Start: mit PIN gleich gesperrt (sonst umginge ein Neustart die PIN).
pub fn beim_start() {
    if PIN.load(Relaxed) != 0 && MODUS.load(Relaxed) & SPERRE_AN != 0 {
        sys::debug_text("Sperre: Start mit PIN – gesperrt");
        sperren();
    }
}

/// Helligkeit während des Schoners: Always-on hält das Licht auf Stufe 1,
/// der Bilderrahmen (Z79) auf der halben eingestellten, sonst aus.
pub fn schoner_helligkeit() -> u8 {
    if GESPERRT.load(Relaxed) && crate::fotorahmen::an() && crate::fotorahmen::NUMMER.load(Relaxed) != 0 {
        return crate::konfig::HELLIGKEIT.load(Relaxed).div_ceil(2).max(1);
    }
    u8::from(GESPERRT.load(Relaxed) && MODUS.load(Relaxed) & (SPERRE_AN | ALWAYS_ON) == SPERRE_AN | ALWAYS_ON)
}

/// Always-on hält das Panel wach: kein automatischer Ruhezustand.
pub fn ruhe_erlaubt() -> bool {
    MODUS.load(Relaxed) & (SPERRE_AN | ALWAYS_ON) != SPERRE_AN | ALWAYS_ON
}

/// Versatz der Always-on-Uhr in Minute `m` (wandert in einem Raster, damit
/// nicht dieselben Bildpunkte stundenlang leuchten).
pub fn versatz(m: i64, spiel_x: i32, spiel_y: i32) -> (i32, i32) {
    let m = m.rem_euclid(60) as i32;
    let fx = (m * 37) % 11;
    let fy = (m * 23) % 7;
    (spiel_x.max(0) * fx / 10 - spiel_x.max(0) / 2, spiel_y.max(0) * fy / 6 - spiel_y.max(0) / 2)
}

// ------------------------------------------------------------ @sperre

const K_ENTSPERREN: u32 = 2;
const K_ZIFFER: u32 = 10;
const K_LOESCHEN: u32 = 20;
const K_OK: u32 = 21;
const K_ABBRUCH: u32 = 22;
/// Wecker/Timer klingelt: abstellen, ohne zu entsperren.
const K_STOPP: u32 = 23;
/// Nach so vielen Fehlversuchen 30 s warten.
const MAX_FEHLER: u32 = 5;

/// Oberkante des Ziffernfelds (darüber Titel, Punkte, Meldung).
const ZIFFERN_Y: i32 = 96;

/// Lage der Ziffernknöpfe (x, y, w, h): 3 × 4, darunter Zurück.
pub fn ziffer_lage(w: i32, h: i32, id: u32) -> (i32, i32, i32, i32) {
    let (kw, kh) = (112, ((h - ZIFFERN_Y - 8) / 5 - 8).clamp(30, 64));
    let x0 = (w - 3 * kw - 2 * 12) / 2;
    let y0 = ZIFFERN_Y;
    let feld = |sp: i32, ze: i32| (x0 + sp * (kw + 12), y0 + ze * (kh + 8), kw, kh);
    match id {
        K_LOESCHEN => feld(0, 3),
        K_OK => feld(2, 3),
        K_ABBRUCH => (x0, y0 + 4 * (kh + 8), 3 * kw + 24, kh.min(40)),
        id if id == K_ZIFFER => feld(1, 3),
        id => {
            let n = (id - K_ZIFFER - 1) as i32;
            feld(n % 3, n / 3)
        }
    }
}

/// Bildschirm-Mitte eines Knopfs des Sperrbildschirms (für Tests).
pub fn knopf_mitte(id: u32) -> (i32, i32) {
    let (w, h) = crate::shell::bildschirm();
    let (x, y, kw, kh) = match id {
        K_ENTSPERREN => entsperren_lage(w, h),
        K_STOPP => stopp_lage(w),
        id => ziffer_lage(w, h, id),
    };
    (x + kw / 2, y + kh / 2)
}

fn entsperren_lage(w: i32, h: i32) -> (i32, i32, i32, i32) {
    (w / 2 - 140, h - 96, 280, 56)
}

fn stopp_lage(w: i32) -> (i32, i32, i32, i32) {
    (w / 2 - 140, 8, 280, 48)
}

/// Wecker oder Timer klingelt gerade.
fn klingelt() -> bool {
    crate::uhr::KLINGELN.load(Relaxed) != 0
}

pub const ENTSPERREN: u32 = K_ENTSPERREN;
pub const STOPP: u32 = K_STOPP;
pub const OK: u32 = K_OK;
pub const ZIFFER: u32 = K_ZIFFER;

#[derive(Default)]
struct Zustand {
    /// Eingegebene Ziffern (Some = Ziffernfeld offen).
    pin: Option<String>,
    fehler: u32,
    /// Zeitzähler (1/100 s), bis zu dem nach Fehlversuchen gewartet wird.
    warten_bis: Option<u32>,
    meldung: Option<&'static str>,
    /// Z80: nächster Termin (Minute, für die er gilt; mit PIN?; Zeile) –
    /// die Datei nur einmal je Minute lesen
    termin: Option<(i64, bool, Option<String>)>,
    /// Z56: Hintergrund des Desktops (einmal geladen, abgedunkelt gezeigt).
    grund: Option<crate::shell::Grund>,
}

/// Unsichtbarer Knopf (gezeichnet wird er im Puffer, Z56).
fn knopf(id: u32, (x, y, w, h): (i32, i32, i32, i32)) {
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, 0x4000_0000 | id, 0);
}

/// Pille mit Text mittig (Knopf des Puffers).
fn pillen_knopf(p: &mut Puffer, (x, y, w, h): (i32, i32, i32, i32), farbe: u32, alpha: u32, s: &str, tf: u32, faktor: i32) {
    sb::pille(p, x, y, w, h, h / 2, farbe, alpha);
    sb::text(p, x + (w - sb::text_breite(s, faktor)) / 2, y + (h - 16 * faktor) / 2, s, tf, faktor);
}

/// Z80: Zeile mit dem nächsten Termin, höchstens `zeichen` lang.
fn termin_zeile(z: &mut Zustand, minute: Option<i64>, zeichen: usize) -> Option<String> {
    let jetzt = minute?.div_euclid(60);
    let geheim = PIN.load(Relaxed) != 0;
    if z.termin.as_ref().is_none_or(|(m, g, _)| (*m, *g) != (jetzt, geheim)) {
        let v = crate::termine::alle();
        z.termin = Some((jetzt, geheim, crate::termine::naechster(&v, jetzt).map(|t| crate::termine::sperrzeile(t, jetzt, geheim))));
    }
    let s = z.termin.as_ref()?.2.as_ref()?;
    Some(if s.chars().count() > zeichen { s.chars().take(zeichen.saturating_sub(2)).chain("..".chars()).collect() } else { s.clone() })
}

/// Z80: Wetter kurz („7° Regen“), wenn das Widget an ist und Werte hat.
fn wetter_kurz(s: &crate::widgets::Stand) -> Option<String> {
    let w = s.wetter.as_ref().filter(|_| s.an & crate::widgets::Kachel::Wetter.bit() != 0)?;
    Some(format!("{}° {}", w.temp.round() as i64, crate::wetter::art_text(w.code)))
}

/// Wetter, Akku und Wecker als kleine Zeile mit Symbolen; Breite für die
/// Mitte.
fn status_breite(s: &crate::widgets::Stand) -> i32 {
    let mut b = 0;
    if let Some(w) = wetter_kurz(s) {
        b += sb::text_breite(&w, 1) + 16;
    }
    if let Some(p) = s.akku {
        b += 26 + sb::text_breite(&format!("{p} %"), 1) + 16;
    }
    if let Some(m) = s.wecker {
        b += 18 + sb::text_breite(&format!("{:02}:{:02}", m / 60, m % 60), 1) + 16;
    }
    (b - 16).max(0)
}

fn status(p: &mut Puffer, x: i32, y: i32, s: &crate::widgets::Stand, farbe: u32) {
    let mut x = x;
    if let Some(w) = wetter_kurz(s) {
        sb::text(p, x, y, &w, farbe, 1);
        x += sb::text_breite(&w, 1) + 16;
    }
    if let Some(a) = s.akku {
        sb::akku(p, x, y + 3, a, farbe);
        let tx = format!("{a} %");
        sb::text(p, x + 26, y, &tx, farbe, 1);
        x += 26 + sb::text_breite(&tx, 1) + 16;
    }
    if let Some(m) = s.wecker {
        sb::glocke(p, x, y + 2, farbe);
        sb::text(p, x + 18, y, &format!("{:02}:{:02}", m / 60, m % 60), farbe, 1);
    }
}

fn zeichnen(z: &mut Zustand) {
    let (w, h) = crate::shell::bildschirm();
    let aod = SCHONER.load(Relaxed);
    let s = crate::widgets::stand();
    let zeit = s.minute.map_or("--:--".to_string(), |l| format!("{:02}:{:02}", l.rem_euclid(86_400) / 3600, l.rem_euclid(3600) / 60));
    let datum = s.minute.map(crate::widgets::datum_text).unwrap_or_default();
    let termin = termin_zeile(z, s.minute, (w / 8 - 6).max(10) as usize);
    let mut knoepfe: Vec<(u32, (i32, i32, i32, i32))> = Vec::new();
    // Z56: Grund – Always-on schwarz, sonst der Desktop-Hintergrund abgedunkelt
    let foto = crate::fotorahmen::puffer(w, h);
    let mit_foto = foto.is_some();
    let mut p = if let Some(mut p) = foto {
        if !aod {
            if z.pin.is_some() { sb::abdunkeln(&mut p, 90, 60) } else { sb::abdunkeln(&mut p, 130, 60) }
        }
        p
    } else if aod {
        Puffer::neu(w.max(1) as usize, h.max(1) as usize, 0)
    } else {
        let g = z.grund.get_or_insert_with(|| crate::shell::hintergrund_grund(&crate::konfig::hintergrund(), w, h));
        let mut p = crate::shell::grund_puffer(g, w, h);
        if z.pin.is_some() { sb::abdunkeln(&mut p, 90, 60) } else { sb::abdunkeln(&mut p, 130, 60) }
        p
    };
    if aod && mit_foto {
        // Z79 Bilderrahmen: Uhr klein unten links auf einem Schatten
        let zh = (h / 8).clamp(40, 90);
        let (dx, dy) = versatz(s.minute.unwrap_or(0) / 60, 16, 8);
        let (x, y) = (28 + dx, h - zh - 50 + dy);
        sb::schatten_unten(&mut p, h - zh - 90, 190);
        sb::ziffern(&mut p, x + 2, y + 2, &zeit, zh, 0x101010);
        sb::ziffern(&mut p, x, y, &zeit, zh, 0xFFFFFF);
        sb::text(&mut p, x, y + zh + 10, &datum, 0xE6ECF5, 1);
        if let Some(t) = &termin {
            // rechts über der Statuszeile, höchstens bis zur Uhr
            let platz = ((w - 28 + dx - x - sb::ziffern_breite(&zeit, zh) - 24) / 8).max(0) as usize;
            let t: String = if t.chars().count() > platz { t.chars().take(platz.saturating_sub(2)).chain("..".chars()).collect() } else { t.clone() };
            sb::text(&mut p, w - 28 - sb::text_breite(&t, 1) + dx, y + zh - 12, &t, 0xE6ECF5, 1);
        }
        status(&mut p, w - 28 - status_breite(&s) + dx, y + zh + 10, &s, 0xE6ECF5);
    } else if aod {
        // Always-on: Grau auf Schwarz, Block wandert jede Minute
        let zh = (h / 5).clamp(48, 120);
        let block_h = zh + 56 + if termin.is_some() { 24 } else { 0 };
        let (dx, dy) = versatz(s.minute.unwrap_or(0) / 60, w / 3, (h - block_h) / 2);
        let y = (h - block_h) / 2 + dy;
        let grau = 0x9AA4B0;
        sb::ziffern(&mut p, (w - sb::ziffern_breite(&zeit, zh)) / 2 + dx, y, &zeit, zh, grau);
        sb::text(&mut p, (w - sb::text_breite(&datum, 1)) / 2 + dx, y + zh + 14, &datum, 0x707A86, 1);
        status(&mut p, (w - status_breite(&s)) / 2 + dx, y + zh + 38, &s, 0x707A86);
        if let Some(t) = &termin {
            // darf nicht über den Rand, wenn der Block wandert
            let b = sb::text_breite(t, 1);
            let x = ((w - b) / 2 + dx).clamp(8, (w - b - 8).max(8));
            sb::text(&mut p, x, y + zh + 62, t, 0x707A86, 1);
        }
    } else if let Some(pin) = &z.pin {
        sb::mitte(&mut p, w, 12, t("Enter PIN", "PIN eingeben"), 0xFFFFFF, 2);
        // Punkte: gefüllt je Ziffer, Ringe bis mindestens 4
        let n = pin.len().max(4) as i32;
        let x0 = (w - (n - 1) * 26) / 2;
        for i in 0..n {
            sb::kreis(&mut p, x0 + i * 26, 60, 7, if (i as usize) < pin.len() { None } else { Some(2) }, 0xFFFFFF, 230);
        }
        if let Some(m) = z.meldung {
            sb::mitte(&mut p, w, 74, m, 0xFF8A8A, 1);
        }
        let wartet = wartet(z);
        let tf = if wartet { 0x7A8494 } else { 0xFFFFFF };
        for n in 0..=9u32 {
            let l = ziffer_lage(w, h, K_ZIFFER + n);
            pillen_knopf(&mut p, l, 0xFFFFFF, if wartet { 14 } else { 34 }, &n.to_string(), tf, 2);
            knoepfe.push((K_ZIFFER + n, l));
        }
        let l = ziffer_lage(w, h, K_LOESCHEN);
        pillen_knopf(&mut p, l, 0xFFFFFF, 20, "<-", 0xFFFFFF, 2);
        knoepfe.push((K_LOESCHEN, l));
        let l = ziffer_lage(w, h, K_OK);
        pillen_knopf(&mut p, l, 0x3A8AE0, if wartet { 90 } else { 230 }, "OK", tf, 2);
        knoepfe.push((K_OK, l));
        let l = ziffer_lage(w, h, K_ABBRUCH);
        pillen_knopf(&mut p, l, 0xFFFFFF, 14, t("Back", "Zurück"), 0xC8D4E8, 1);
        knoepfe.push((K_ABBRUCH, l));
    } else {
        // oben Akku und Wecker (wenn der Wecker klingelt: Stopp-Knopf)
        if !klingelt() {
            let b = status_breite(&s);
            if b > 0 {
                sb::pille(&mut p, (w - b) / 2 - 14, 12, b + 28, 26, 13, 0x000000, 70);
                status(&mut p, (w - b) / 2, 17, &s, 0xE6ECF5);
            }
        }
        let zh = (h * 27 / 100).clamp(56, 160);
        // klingelt der Wecker, liegt oben „Stopp“: Uhr etwas tiefer
        let y = if klingelt() { 66 } else { 52 };
        sb::ziffern(&mut p, (w - sb::ziffern_breite(&zeit, zh)) / 2 + 2, y + 2, &zeit, zh, 0x101820);
        sb::ziffern(&mut p, (w - sb::ziffern_breite(&zeit, zh)) / 2, y, &zeit, zh, 0xFFFFFF);
        sb::mitte(&mut p, w, y + zh + 14, &datum, 0xE6ECF5, 2);
        if let Some(t) = &termin {
            sb::mitte(&mut p, w, y + zh + 50, t, 0xC8D4E8, 1);
        }
        // Entsperren: Pille mit Schloss
        let pin = PIN.load(Relaxed) != 0;
        let a = if pin { t("Unlock with PIN", "Mit PIN entsperren") } else { t("Unlock", "Entsperren") };
        let l = entsperren_lage(w, h);
        sb::pille(&mut p, l.0, l.1, l.2, l.3, l.3 / 2, 0xFFFFFF, 46);
        let faktor = if sb::text_breite(a, 2) <= l.2 - 96 { 2 } else { 1 };
        let tb = sb::text_breite(a, faktor);
        let x0 = l.0 + (l.2 - tb - 36) / 2;
        sb::schloss(&mut p, x0 + 12, l.1 + (l.3 - 28) / 2, 0xFFFFFF);
        sb::text(&mut p, x0 + 36, l.1 + (l.3 - 16 * faktor) / 2, a, 0xFFFFFF, faktor);
        knoepfe.push((K_ENTSPERREN, l));
        sb::mitte(&mut p, w, h - 28, t("or swipe", "oder wischen"), 0xB0BCD0, 1);
    }
    // Wecker/Timer klingelt: oben „Stopp“ (die Uhr liegt unter der Sperre)
    if klingelt() && !aod {
        let l = stopp_lage(w);
        pillen_knopf(&mut p, l, 0xD04848, 240, t("Stop alarm", "Wecker stoppen"), 0xFFFFFF, 2);
        knoepfe.push((K_STOPP, l));
    }
    // RGB565 als Bytes ohne Kopie (beide Ziele little-endian; spart 450 KB)
    // SAFETY: u16-Puffer, Länge in Bytes = 2 × Anzahl, Ausrichtung von u8 = 1.
    let roh: &[u8] = unsafe { core::slice::from_raw_parts(p.px.as_ptr().cast::<u8>(), p.px.len() * 2) };
    sys::neuzeichnen(1);
    sys::fenster((w - 1) as u32, (h - 1) as u32, 0x41_000000, 0, None);
    sys::palettenbild(roh, (p.w as u32) << 16 | p.h as u32, 0, 16, &[], 0);
    for (id, l) in knoepfe {
        knopf(id, l);
    }
    sys::neuzeichnen(2);
}

/// Nach zu vielen Fehlversuchen: Wartezeit läuft noch.
fn wartet(z: &Zustand) -> bool {
    z.warten_bis.is_some_and(|b| sys::zeitzaehler().wrapping_sub(b) > u32::MAX / 2)
}

/// Antippen „Entsperren“ oder ein Wisch: ohne PIN frei, sonst Ziffernfeld.
fn weiter(z: &mut Zustand) -> bool {
    if PIN.load(Relaxed) == 0 {
        return true;
    }
    if z.pin.is_none() {
        z.pin = Some(String::new());
        z.meldung = None;
    }
    false
}

/// Programm `@sperre`: liegt über allem, bis entsperrt ist.
pub fn programm() {
    GESPERRT.store(true, Relaxed);
    sys::maske(0xC000_0027);
    let mut z = Zustand::default();
    let mut erst = true;
    let foto = || crate::fotorahmen::NUMMER.load(Relaxed);
    crate::fotorahmen::gleich_weiter();
    let mut zuletzt = (crate::widgets::stand(), SCHONER.load(Relaxed), klingelt(), false, foto());
    sys::debug_text("Sperre: gesperrt");
    loop {
        let frei = match sys::warte_ereignis_max(100) {
            0 => {
                crate::fotorahmen::takt();
                // Ende der Wartezeit: Ziffernfeld wieder normal zeichnen
                if z.warten_bis.is_some() && !wartet(&z) {
                    z.warten_bis = None;
                    z.meldung = None;
                }
                let jetzt = (crate::widgets::stand(), SCHONER.load(Relaxed), klingelt(), z.warten_bis.is_some(), foto());
                if jetzt != zuletzt {
                    // aufgeweckt: Ziffernfeld neu, alte Eingabe weg
                    if zuletzt.1 && !jetzt.1 {
                        z.pin = None;
                    }
                    zuletzt = jetzt;
                    zeichnen(&mut z);
                }
                false
            }
            1 => {
                zeichnen(&mut z);
                if erst {
                    // Ebene 2: über Taskleiste, Tastatur und Meldungen, und
                    // immer aktiv (Wischen erreicht nicht die App darunter)
                    sys::fensterebene(2, u32::MAX, 2);
                    erst = false;
                }
                false
            }
            2 => {
                let _ = sys::taste();
                false
            }
            3 => {
                let id = sys::knopf_id() >> 8;
                let wartet = wartet(&z);
                let frei = match id {
                    K_ENTSPERREN => weiter(&mut z),
                    K_STOPP => {
                        crate::uhr::KLINGELN.store(0, Relaxed);
                        sys::debug_text("Sperre: Wecker gestoppt");
                        false
                    }
                    K_ABBRUCH => {
                        z.pin = None;
                        false
                    }
                    K_LOESCHEN => {
                        if let Some(p) = z.pin.as_mut() {
                            p.pop();
                        }
                        false
                    }
                    id if (K_ZIFFER..K_ZIFFER + 10).contains(&id) && !wartet => {
                        if let Some(p) = z.pin.as_mut().filter(|p| p.len() < 8) {
                            p.push(char::from(b'0' + (id - K_ZIFFER) as u8));
                        }
                        z.meldung = None;
                        false
                    }
                    K_OK if !wartet => {
                        let p = z.pin.take().unwrap_or_default();
                        if pin_pruefsumme(&p) == PIN.load(Relaxed) {
                            true
                        } else {
                            z.fehler += 1;
                            sys::debug_text(&format!("Sperre: falsche PIN ({}. Versuch)", z.fehler));
                            z.pin = Some(String::new());
                            if z.fehler >= MAX_FEHLER {
                                z.fehler = 0;
                                z.warten_bis = Some(sys::zeitzaehler().wrapping_add(3000));
                                z.meldung = Some(t("Too many tries - wait 30 s", "Zu viele Versuche - 30 s warten"));
                            } else {
                                z.meldung = Some(t("Wrong PIN", "Falsche PIN"));
                            }
                            false
                        }
                    }
                    _ => false,
                };
                if !frei {
                    zeichnen(&mut z);
                }
                frei
            }
            6 => {
                let m = sys::maus(7);
                if m != 0 && z.pin.is_none() && !SCHONER.load(Relaxed) {
                    let f = weiter(&mut z);
                    if !f {
                        zeichnen(&mut z);
                    }
                    f
                } else {
                    false
                }
            }
            _ => false,
        };
        if frei {
            // Erst gehen, wenn die Wischbewegung zu Ende ist (0,3 s ohne
            // Scrollen, Finger los; höchstens 3 s): sonst bekäme die App
            // darunter den Rest des Wischs (Review Z51)
            let t0 = sys::zeitzaehler();
            let mut ruhig_seit = t0;
            while sys::zeitzaehler().wrapping_sub(t0) < 300 {
                if sys::warte_ereignis_max(5) == 6 {
                    let _ = sys::maus(7);
                    ruhig_seit = sys::zeitzaehler();
                }
                if sys::maus(2) & 1 != 0 {
                    ruhig_seit = sys::zeitzaehler();
                }
                if sys::zeitzaehler().wrapping_sub(ruhig_seit) >= 30 {
                    break;
                }
            }
            sys::debug_text("Sperre: entsperrt");
            GESPERRT.store(false, Relaxed);
            crate::fotorahmen::freigeben();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_regeln() {
        assert!(pin_gueltig("1234") && pin_gueltig("12345678"));
        assert!(!pin_gueltig("123") && !pin_gueltig("123456789") && !pin_gueltig("12a4"));
        assert_ne!(pin_pruefsumme("1234"), pin_pruefsumme("1235"));
        assert_ne!(pin_pruefsumme(""), 0);
    }

    #[test]
    fn versatz_bleibt_im_rahmen() {
        for m in 0..120 {
            let (dx, dy) = versatz(m, 200, 100);
            assert!((-100..=100).contains(&dx) && (-50..=50).contains(&dy), "{m}: {dx} {dy}");
        }
        assert_ne!(versatz(0, 200, 100), versatz(1, 200, 100));
    }
}
