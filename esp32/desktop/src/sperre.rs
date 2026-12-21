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
use kern::sys;

/// Einstellungen: Bit 0 = Sperrbildschirm, Bit 1 = Always-on.
pub static MODUS: AtomicU8 = AtomicU8::new(0);
pub const SPERRE_AN: u8 = 1;
pub const ALWAYS_ON: u8 = 2;
/// Prüfsumme der PIN (0 = keine PIN).
pub static PIN: AtomicU32 = AtomicU32::new(0);

/// Der Sperrbildschirm liegt gerade über allem.
pub static GESPERRT: AtomicBool = AtomicBool::new(false);
/// Die Firmware hat den Bildschirm abgeschaltet bzw. gedimmt (Schoner).
pub static SCHONER: AtomicBool = AtomicBool::new(false);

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
/// sonst aus.
pub fn schoner_helligkeit() -> u8 {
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

fn text(x: i32, y: i32, s: &str, farbe: u32, faktor: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | (faktor.max(1) - 1) << 24 | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn mitte(w: i32, y: i32, s: &str, farbe: u32, faktor: u32) {
    let b = 8 * faktor as i32 * s.chars().count() as i32;
    text((w - b) / 2, y, s, farbe, faktor);
}

fn rechteck(x: i32, y: i32, w: i32, h: i32, c: u32) {
    if w > 0 && h > 0 {
        sys::rechteck((x as u32) << 16 | w as u32, (y as u32) << 16 | h as u32, c);
    }
}

/// Lage der Ziffernknöpfe (x, y, w, h): 3 × 4, darunter Abbrechen.
pub fn ziffer_lage(w: i32, h: i32, id: u32) -> (i32, i32, i32, i32) {
    let (kw, kh) = (96, (h - 200).clamp(160, 320) / 4 - 8);
    let x0 = (w - 3 * kw - 2 * 12) / 2;
    let y0 = 120;
    let feld = |sp: i32, ze: i32| (x0 + sp * (kw + 12), y0 + ze * (kh + 8), kw, kh);
    match id {
        K_LOESCHEN => feld(0, 3),
        K_OK => feld(2, 3),
        K_ABBRUCH => (x0, y0 + 4 * (kh + 8), 3 * kw + 24, 40),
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
}

fn knopf(id: u32, (x, y, w, h): (i32, i32, i32, i32), farbe: u32, s: &str, tf: u32) {
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, farbe);
    let b = 8 * s.chars().count() as i32;
    text(x + (w - b) / 2, y + (h - 16) / 2, s, tf, 1);
}

fn zeichnen(z: &Zustand) {
    let (w, h) = crate::shell::bildschirm();
    let aod = SCHONER.load(Relaxed);
    let s = crate::widgets::stand();
    sys::neuzeichnen(1);
    sys::fenster((w - 1) as u32, (h - 1) as u32, 0x41_000000, 0, None);
    rechteck(0, 0, w, h, if aod { 0 } else { 0x0E1626 });
    let faktor = (w / 140).clamp(4, 9) as u32;
    let zeit = s.minute.map_or("--:--".to_string(), |l| format!("{:02}:{:02}", l.rem_euclid(86_400) / 3600, l.rem_euclid(3600) / 60));
    let datum = s.minute.map(crate::widgets::datum_text).unwrap_or_default();
    let mut unten = Vec::new();
    if let Some(p) = s.akku {
        unten.push(format!("{} {p} %", t("Battery", "Akku")));
    }
    if let Some(m) = s.wecker {
        unten.push(format!("{} {:02}:{:02}", t("Alarm", "Wecker"), m / 60, m % 60));
    }
    let unten = unten.join("   ");
    let zh = 16 * faktor as i32;
    if aod {
        // Always-on: Grau auf Schwarz, Block wandert jede Minute
        let block_h = zh + 64;
        let (dx, dy) = versatz(s.minute.unwrap_or(0) / 60, w / 3, (h - block_h) / 2);
        let y = (h - block_h) / 2 + dy;
        let grau = 0x9AA4B0;
        let b = 8 * faktor as i32 * zeit.chars().count() as i32;
        text((w - b) / 2 + dx, y, &zeit, grau, faktor);
        let bd = 8 * datum.chars().count() as i32;
        text((w - bd) / 2 + dx, y + zh + 16, &datum, 0x707A86, 1);
        let bu = 8 * unten.chars().count() as i32;
        text((w - bu) / 2 + dx, y + zh + 40, &unten, 0x707A86, 1);
    } else if let Some(p) = &z.pin {
        mitte(w, 24, t("Enter PIN", "PIN eingeben"), 0xFFFFFF, 2);
        let punkte: String = p.chars().map(|_| '*').collect();
        mitte(w, 68, if punkte.is_empty() { "_" } else { &punkte }, 0xFFFFFF, 2);
        let wartet = wartet(z);
        for n in 0..=9u32 {
            knopf(K_ZIFFER + n, ziffer_lage(w, h, K_ZIFFER + n), 0x2A3A56, &n.to_string(), if wartet { 0x606A78 } else { 0xFFFFFF });
        }
        knopf(K_LOESCHEN, ziffer_lage(w, h, K_LOESCHEN), 0x2A3A56, "<-", 0xFFFFFF);
        knopf(K_OK, ziffer_lage(w, h, K_OK), 0x3A7AC0, "OK", 0xFFFFFF);
        knopf(K_ABBRUCH, ziffer_lage(w, h, K_ABBRUCH), 0x1E2A40, t("Back", "Zurück"), 0xB8C8E0);
        if let Some(m) = z.meldung {
            mitte(w, 100, m, 0xFF7070, 1);
        }
    } else {
        let y = h / 2 - zh - 40;
        mitte(w, y, &zeit, 0xFFFFFF, faktor);
        mitte(w, y + zh + 16, &datum, 0xB8C8E0, 1);
        mitte(w, y + zh + 40, &unten, 0xB8C8E0, 1);
        // Schloss
        // Schloss zwischen Text und Knopf
        let (sx, sy) = (w / 2, y + zh + 78);
        rechteck(sx - 14, sy, 28, 22, 0xB8C8E0);
        rechteck(sx - 10, sy - 14, 4, 14, 0xB8C8E0);
        rechteck(sx + 6, sy - 14, 4, 14, 0xB8C8E0);
        rechteck(sx - 10, sy - 18, 20, 4, 0xB8C8E0);
        let pin = PIN.load(Relaxed) != 0;
        let a = if pin { t("Unlock with PIN", "Mit PIN entsperren") } else { t("Unlock", "Entsperren") };
        knopf(K_ENTSPERREN, entsperren_lage(w, h), 0x2A3A56, a, 0xFFFFFF);
        mitte(w, h - 30, t("or swipe", "oder wischen"), 0x8090A8, 1);
    }
    // Wecker/Timer klingelt: oben „Stopp“ (die Uhr liegt unter der Sperre)
    if klingelt() && !aod {
        knopf(K_STOPP, stopp_lage(w), 0xC04040, t("Stop alarm", "Wecker stoppen"), 0xFFFFFF);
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
    let mut zuletzt = (crate::widgets::stand(), SCHONER.load(Relaxed), klingelt(), false);
    sys::debug_text("Sperre: gesperrt");
    loop {
        let frei = match sys::warte_ereignis_max(100) {
            0 => {
                // Ende der Wartezeit: Ziffernfeld wieder normal zeichnen
                if z.warten_bis.is_some() && !wartet(&z) {
                    z.warten_bis = None;
                    z.meldung = None;
                }
                let jetzt = (crate::widgets::stand(), SCHONER.load(Relaxed), klingelt(), z.warten_bis.is_some());
                if jetzt != zuletzt {
                    // aufgeweckt: Ziffernfeld neu, alte Eingabe weg
                    if zuletzt.1 && !jetzt.1 {
                        z.pin = None;
                    }
                    zuletzt = jetzt;
                    zeichnen(&z);
                }
                false
            }
            1 => {
                zeichnen(&z);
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
                    zeichnen(&z);
                }
                frei
            }
            6 => {
                let m = sys::maus(7);
                if m != 0 && z.pin.is_none() && !SCHONER.load(Relaxed) {
                    let f = weiter(&mut z);
                    if !f {
                        zeichnen(&z);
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
