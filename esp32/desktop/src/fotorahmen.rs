//! Z79: Bilderrahmen – Always-on mit wechselnden Fotos von der SD-Karte.
//!
//! Das Sperrbild selbst soll klein und sicher bleiben: Ein eigenes Programm
//! ohne Fenster (`@fotos`) lädt je ein Bild, bringt es auf Bildschirmgrösse
//! und legt es hier ab; dann endet es und gibt seinen Speicher frei. Das
//! Sperrbild zeigt, was hier liegt. Kaputte oder zu grosse Bilder überspringt
//! es; ohne Bilder bleibt die gewöhnliche Always-on-Uhr.

use crate::sperre::{ALWAYS_ON, FOTOS, GESPERRT, MODUS, SCHLAEFT, SCHONER, SPERRE_AN};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use kern::grafik::Puffer;
use kern::sys;
use std::sync::Mutex;

/// Ordner mit Bildern, der erste mit Bildern gilt.
pub const ORDNER: [&str; 5] = ["/sd0/1/ESP32-OS/Fotos", "/sd0/1/Fotos", "/sd0/1/Bilder", "/sd0/1/Pictures", "/sd0/1/DCIM"];
/// Höchstens so viele Bilder.
const MAX: usize = 5000;
/// Anzeigedauer je Bild (Sekunden).
const DAUER: u32 = 60;
/// So viele Bilder hintereinander versuchen, bevor es aufgibt.
const VERSUCHE: u32 = 8;
/// So viel System-Heap bleibt neben dem Bild frei: Programme (der Wecker!)
/// starten nur mit 512 KB.
const RESERVE: usize = 1024 * 1024;

struct Bild {
    w: usize,
    h: usize,
    px: Vec<u16>,
}

/// Liegt im System-Heap (überlebt `@fotos`).
static BILD: Mutex<Option<Bild>> = Mutex::new(None);
/// Nummer des abgelegten Bilds (0 = keins da); geändert nur unter der Sperre
/// von [`BILD`].
pub static NUMMER: AtomicU32 = AtomicU32::new(0);
static ZAEHLER: AtomicU32 = AtomicU32::new(0);
/// Laufende Nummer des nächsten Bilds im Ordner.
static NAECHSTES: AtomicU32 = AtomicU32::new(0);
/// Wann das nächste geladen wird (Sekunden seit dem Start; 0 = gleich).
static WANN: AtomicU32 = AtomicU32::new(0);

/// Bilderrahmen eingestellt (nur zusammen mit Sperre und Always-on)?
pub fn an() -> bool {
    let alle = SPERRE_AN | ALWAYS_ON | FOTOS;
    MODUS.load(Relaxed) & alle == alle
}

fn ist_bild(name: &str) -> bool {
    !name.starts_with('.') && name.rsplit_once('.').is_some_and(|(_, x)| ["jpg", "jpeg", "png", "bmp"].iter().any(|k| x.eq_ignore_ascii_case(k)))
}

/// Bilder des ersten Ordners, der welche hat (Pfade, nach Namen sortiert),
/// samt seinen Unterordnern: Kameras legen sie in `DCIM/100…` ab.
pub fn bilder() -> Vec<String> {
    for o in ORDNER {
        let mut v = Vec::new();
        let mut ordner = vec![(o.to_string(), 0)];
        while let Some((p, tiefe)) = ordner.pop() {
            for e in crate::dateimanager::lesen(&p).unwrap_or_default() {
                if e.ordner && tiefe == 0 && !e.name.starts_with('.') {
                    ordner.push((format!("{p}/{}", e.name), 1));
                } else if !e.ordner && ist_bild(&e.name) && v.len() < MAX {
                    v.push(format!("{p}/{}", e.name));
                }
            }
        }
        if !v.is_empty() {
            v.sort_by_key(|p| p.to_lowercase());
            return v;
        }
    }
    Vec::new()
}

/// Vom Sperrbild, einmal je Sekunde: zur rechten Zeit das nächste laden.
pub fn takt() {
    // im Ruhezustand ist das Panel aus
    if !an() || !SCHONER.load(Relaxed) || SCHLAEFT.load(Relaxed) {
        return;
    }
    // Nicht um den Minutenwechsel: Laden braucht kurz viel Speicher, und
    // dann klingelt der Wecker. Das erste Bild kommt sofort.
    let t = kern::zeit::unix();
    if WANN.load(Relaxed) != 0 && t >= crate::konfig::UHR_GUELTIG_AB && !(10..50).contains(&t.rem_euclid(60)) {
        return;
    }
    let jetzt = (sys::zeit_ns() / 1_000_000_000) as u32;
    if jetzt >= WANN.load(Relaxed) {
        WANN.store(jetzt + DAUER, Relaxed);
        if !kern::datei::einhaengungen().iter().any(|(p, _)| p == "sd0/1") {
            return;
        }
        if let Err(e) = kern::starte_name("@fotos") {
            sys::debug_text(&format!("Bilderrahmen: Start fehlgeschlagen ({e:?})\n"));
        }
    }
}

/// Beim nächsten [`takt`] gleich weiter (Beginn der Anzeige, Tests).
pub fn gleich_weiter() {
    WANN.store(0, Relaxed);
}

/// Bild freigeben (entsperrt).
pub fn freigeben() {
    crate::shell::sperre_vorbereiten(&BILD);
    kern::kern_abschnitt(|| {
        let mut b = BILD.lock().unwrap_or_else(|e| e.into_inner());
        *b = None;
        NUMMER.store(0, Relaxed);
    });
    gleich_weiter();
}

/// Aktuelles Bild als Puffer im Heap des Aufrufers.
pub fn puffer(w: i32, h: i32) -> Option<Puffer> {
    if NUMMER.load(Relaxed) == 0 || !an() {
        return None;
    }
    let mut p = Puffer::neu(w.max(1) as usize, h.max(1) as usize, 0);
    crate::shell::sperre_vorbereiten(&BILD);
    let da = kern::geschuetzt(|| match &*BILD.lock().unwrap_or_else(|e| e.into_inner()) {
        Some(b) if b.w == p.w && b.h == p.h && b.px.len() == p.px.len() => {
            p.px.copy_from_slice(&b.px);
            true
        }
        _ => false,
    });
    da.then_some(p)
}

/// Bild ablegen; false, wenn der System-Heap nicht reicht oder inzwischen
/// entsperrt wurde ([`freigeben`] kommt nach dem Entsperren).
fn ablegen(w: u32, h: u32, px: &[u16]) -> bool {
    crate::shell::sperre_vorbereiten(&BILD);
    kern::kern_abschnitt(|| {
        let mut b = BILD.lock().unwrap_or_else(|e| e.into_inner());
        // das alte zuerst weg: nie zwei Bilder im System-Heap
        *b = None;
        let mut neu = Vec::new();
        if !an() || !GESPERRT.load(Relaxed) || kern::system_frei() < 2 * px.len() + RESERVE || neu.try_reserve_exact(px.len()).is_err() {
            NUMMER.store(0, Relaxed);
            return false;
        }
        neu.extend_from_slice(px);
        *b = Some(Bild { w: w as usize, h: h as usize, px: neu });
        NUMMER.store(ZAEHLER.fetch_add(1, Relaxed).wrapping_add(1).max(1), Relaxed);
        true
    })
}

/// Programm „@fotos“ (unsichtbar): nächstes ladbares Bild ablegen.
pub fn programm() {
    let v = bilder();
    let (w, h) = crate::shell::bildschirm();
    let (w, h) = (w.max(1) as u32, h.max(1) as u32);
    for _ in 0..VERSUCHE.min(v.len() as u32) {
        let pfad = &v[NAECHSTES.fetch_add(1, Relaxed) as usize % v.len()];
        match crate::bildbetrachter::laden(pfad) {
            Ok(b) if !b.is_empty() && b[0].w > 0 && b[0].h > 0 => {
                let px = crate::shell::fuellend565(&b[0], w, h);
                drop(b);
                if !ablegen(w, h, &px) {
                    sys::debug_text("Bilderrahmen: Bild nicht abgelegt (entsperrt oder Speicher knapp)\n");
                }
                break;
            }
            Ok(_) => {}
            Err(f) => sys::debug_text(&format!("Bilderrahmen: {pfad}: {f}\n")),
        }
    }
    sys::ende();
}
