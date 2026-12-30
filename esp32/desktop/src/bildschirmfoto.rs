//! Bildschirmfoto (P6, Auftrag 12.3): `@screenshot` – ausgelöst über das
//! Startmenü oder einen langen Druck auf die Uhr der Taskleiste. Wartet,
//! bis Menü/Kontextmenü weg sind, nimmt den ganzen Bildschirm auf und
//! speichert ihn als JPEG mit Hardware-Kodierung, sonst als PNG, unter
//! `/sd0/1/Screenshots` (ohne SD-Karte: `/rd/1/Screenshots`). Die Datei wird
//! zur Kontrolle wieder gelesen; danach meldet ein Dialog den Pfad.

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
    if let Some(bild) = crate::jpeg::kodieren(&p.px, w, h) {
        let name = dateiname().replace(".png", ".jpg");
        let mut pfad = format!("{o}/{name}");
        let mut zusatz = 2;
        while crate::dateimanager::art(&pfad).is_some() {
            pfad = format!("{o}/{}", name.replace(".jpg", &format!("_{zusatz}.jpg")));
            zusatz += 1;
        }
        let (code, geschrieben) = datei::erstellen(&pfad, &bild);
        if code != datei::OK || geschrieben as usize != bild.len() {
            let _ = datei::loeschen(&pfad);
            return Err(if code == datei::OK {
                format!("{pfad}: {}", t("incomplete write", "unvollständig geschrieben"))
            } else {
                format!("{}: {}", pfad, crate::dateimanager::fehlertext(code))
            });
        }
        let mut puffer = [0u8; 4096];
        for (i, teil) in bild.chunks(puffer.len()).enumerate() {
            let (code, gelesen) = datei::lesen(&pfad, (i * puffer.len()) as u64, &mut puffer[..teil.len()]);
            if (code != datei::OK && code != datei::EOF)
                || gelesen as usize != teil.len()
                || &puffer[..teil.len()] != teil
            {
                return Err(format!("{pfad}: {}", t("check failed", "Prüfung fehlgeschlagen")));
            }
        }
        return Ok((pfad, bild.len()));
    }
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
            crate::notify::gespeichert(
                t("Screenshot", "Bildschirmfoto"),
                t("Screenshot saved", "Bildschirmfoto gespeichert"),
                &pfad,
            );
        }
        Err(f) => {
            sys::debug_text(&format!("Screenshot: Fehler {f}\n"));
            melden(t("Screenshot", "Bildschirmfoto"), &format!("{} {f}", t("Not saved:", "Nicht gespeichert:")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    static FEHLER: AtomicBool = AtomicBool::new(false);

    fn kodierer(_: &[u16], _: usize, _: usize) -> Result<Vec<u8>, String> {
        if FEHLER.load(Ordering::Relaxed) { Err("Testfehler".into()) } else { Ok(vec![0xff, 0xd8, 0xff, 0xd9]) }
    }

    #[test]
    fn jpeg_speichern_und_png_fallback() {
        const KIND: &str = "ESP32OS_SCREENSHOT_JPEG_TEST";
        if std::env::var_os(KIND).is_none() {
            let aus = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "bildschirmfoto::tests::jpeg_speichern_und_png_fallback"])
                .env(KIND, "1")
                .output()
                .unwrap();
            assert!(
                aus.status.success() && String::from_utf8_lossy(&aus.stdout).contains("1 passed"),
                "{}{}",
                String::from_utf8_lossy(&aus.stdout),
                String::from_utf8_lossy(&aus.stderr)
            );
            return;
        }
        let wurzel = std::env::temp_dir().join(format!("esp32os_jpeg_test_{}", std::process::id()));
        std::fs::create_dir(&wurzel).unwrap();
        kern::init(&kern::PC, crate::PROGRAMME);
        kern::datei::einhaengen("/sd0/1", &wurzel);
        crate::jpeg::kodierer_setzen(kodierer);
        let p = Puffer::neu(16, 16, 0);
        let (pfad, n) = speichern(&p).unwrap();
        assert!(pfad.ends_with(".jpg"));
        assert_eq!(n, 4);
        let ordner = wurzel.join("Screenshots");
        let jpg = ordner.join(pfad.rsplit('/').next().unwrap());
        assert_eq!(std::fs::read(&jpg).unwrap(), [0xff, 0xd8, 0xff, 0xd9]);
        let (zweiter, _) = speichern(&p).unwrap();
        assert_ne!(pfad, zweiter);
        FEHLER.store(true, Ordering::Relaxed);
        let (png, _) = speichern(&p).unwrap();
        assert!(png.ends_with(".png"));
        std::fs::remove_file(jpg).unwrap();
        std::fs::remove_file(ordner.join(zweiter.rsplit('/').next().unwrap())).unwrap();
        std::fs::remove_file(ordner.join(png.rsplit('/').next().unwrap())).unwrap();
        std::fs::remove_dir(ordner).unwrap();
        std::fs::remove_dir(wurzel).unwrap();
    }
}
