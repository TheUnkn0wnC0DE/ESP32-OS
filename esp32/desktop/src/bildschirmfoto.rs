//! Bildschirmfoto (P6, Auftrag 12.3): `@screenshot` – ausgelöst über das
//! Startmenü oder einen langen Druck auf die Uhr der Taskleiste. Wartet,
//! bis Menü/Kontextmenü weg sind, nimmt den ganzen Bildschirm auf und
//! speichert ihn als PNG unter `/sd0/1/Screenshots` (ohne SD-Karte:
//! `/rd/1/Screenshots`). Die Datei wird zur Kontrolle wieder gelesen und
//! dekodiert; danach meldet ein Dialog den Pfad. Das Foto hat die volle
//! Auflösung des Displays; ausser dem Bild (RGB565) liegt nichts davon ganz
//! im Speicher.

use crate::shell::melden;
use kern::grafik::{Puffer, von565};
use kern::sprache::t;
use kern::{datei, sys};
use kolibri::dekoder::{Strom, png_zeilen};

/// Zielordner: SD-Karte, wenn eingehängt, sonst intern.
pub fn ordner() -> &'static str {
    if datei::einhaengungen().iter().any(|(p, _)| p == "sd0/1") { "/sd0/1/Screenshots" } else { "/rd/1/Screenshots" }
}

/// Dateiname aus der Ortszeit: `ESP32-OS_2026-11-22_01-23-45.png`.
pub fn dateiname() -> String {
    let l = kern::zeit::lokal(kern::zeit::unix());
    let (y, m, d) = kern::zeit::datum_aus_tagen(l.div_euclid(86_400));
    let s = l.rem_euclid(86_400);
    format!("ESP32-OS_{y:04}-{m:02}-{d:02}_{:02}-{:02}-{:02}.png", s / 3600, s / 60 % 60, s % 60)
}

/// Bildschirm in `p` aufnehmen, möglichst ohne halb gezeichnete Fenster.
fn aufnehmen(p: &mut Puffer) {
    for _ in 0..20 {
        if sys::mitlesen(p, 0, None).is_some() {
            return;
        }
        sys::warten(1);
    }
    sys::komponieren(p, true);
}

/// Aufnahme speichern und prüfen. Ergebnis: Pfad und Grösse.
fn speichern(p: &Puffer) -> Result<(String, usize), String> {
    let (w, h) = (p.gw(), p.gh());
    let o = ordner();
    let _ = datei::ordner_erstellen(o);
    let mut pfad = format!("{o}/{}", dateiname());
    // gleiche Sekunde (zweimal kurz hintereinander) → Zusatz
    let mut n = 2;
    while crate::dateimanager::art(&pfad).is_some() {
        pfad = format!("{o}/{}", dateiname().replace(".png", &format!("_{n}.png")));
        n += 1;
    }
    let (mut n, mut code) = (0usize, datei::OK);
    let ganz = kolibri::kodierer::png_strom(w, h, &mut |y, x| von565(p.px[y * w + x]), &mut |stueck| {
        (code, _) = if n == 0 { datei::erstellen(&pfad, stueck) } else { datei::schreiben(&pfad, n as u64, stueck) };
        n += stueck.len();
        code == datei::OK
    });
    if !ganz {
        // kein halbes Bild liegen lassen
        let _ = datei::loeschen(&pfad);
        return Err(format!("{}: {}", pfad, crate::dateimanager::fehlertext(code)));
    }
    // Kontrolle: zurücklesen und dekodieren
    let mut gelesen = 0;
    let mut datei = Strom::datei(|ab, ziel| {
        let (c, m) = datei::lesen(&pfad, ab, ziel);
        let m = if c == datei::OK || c == datei::EOF { m as usize } else { 0 };
        gelesen += m;
        m
    });
    let gleich = png_zeilen(&mut datei, &mut |y, rgb| {
        let soll = p.px[y * w..].iter().map(|&c| von565(c).to_be_bytes());
        rgb.chunks_exact(3).zip(soll).all(|(a, b)| *a == b[1..])
    });
    drop(datei);
    if gleich != Ok((w as u32, h as u32)) || gelesen != n {
        return Err(format!("{pfad}: {}", t("check failed", "Prüfung fehlgeschlagen")));
    }
    Ok((pfad, n))
}

/// Programm „@screenshot“.
pub fn programm() {
    // Menü bzw. Kontextmenü verschwinden lassen, dann aufnehmen
    sys::warten(60);
    // … und warten, bis das Bild ruhig steht (höchstens 1,5 s): unter Last
    // zeigte die Taskleiste sonst noch den gedrückten Startknopf
    let (w, h) = crate::shell::bildschirm();
    let mut p = Puffer::fuer_display(w as usize, h as usize, 0);
    let mut pruefsumme = || {
        aufnehmen(&mut p);
        p.px.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &p| (h ^ u64::from(p)).wrapping_mul(0x100_0000_01b3))
    };
    let mut alt = pruefsumme();
    for _ in 0..15 {
        sys::warten(10);
        let neu = pruefsumme();
        if neu == alt {
            break;
        }
        alt = neu;
    }
    match speichern(&p) {
        Ok((pfad, n)) => {
            sys::debug_text(&format!("Screenshot: {pfad} ({n} Bytes, gelesen und geprüft)\n"));
            crate::notify::gespeichert(t("Screenshot", "Bildschirmfoto"), t("Screenshot saved", "Bildschirmfoto gespeichert"), &pfad);
        }
        Err(f) => {
            sys::debug_text(&format!("Screenshot: Fehler {f}\n"));
            melden(t("Screenshot", "Bildschirmfoto"), &format!("{} {f}", t("Not saved:", "Nicht gespeichert:")));
        }
    }
}
