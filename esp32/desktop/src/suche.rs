//! Z54: Suche im Startmenü und zuletzt benutzte Programme.
//!
//! „Suchen...“ im Startmenü öffnet oben am Bildschirm ein Suchfeld (die
//! Bildschirmtastatur liegt unten). Ohne Eingabe stehen dort die zuletzt
//! gestarteten Programme, mit Eingabe die passenden – nach Namen in beiden
//! Sprachen, Anfang vor Wortanfang vor Teil des Namens. Ein Tipp startet.

use crate::shell::{Anwendung, anwendungen, bild_auf, symbol};
use kern::sprache::t;
use kern::sys;
use kolibri::boxlib::{EditBox, edit_box_draw, edit_box_key, edit_box_mouse};

/// Höhe des Suchfensters: passt über die Bildschirmtastatur (sie liegt
/// über der Taskleiste: 360 − 48 − 234 = 78).
pub const HOEHE: i32 = 78;
const GRUND: u32 = 0xF4F4F4;
const K_ZU: u32 = 2;
/// Treffer: 100 + Index.
pub const TREFFER: u32 = 100;
pub const MAX: usize = 5;
const SPALTEN: i32 = 5;

/// Lage des Treffers `i` (x, y, w, h) im Fenster.
pub fn treffer_lage(i: usize, breite: i32) -> (i32, i32, i32, i32) {
    let w = (breite - 8) / SPALTEN;
    let (sp, ze) = (i as i32 % SPALTEN, i as i32 / SPALTEN);
    (4 + sp * w, 41 + ze * 36, w - 4, 34)
}

fn klein(s: &str) -> String {
    s.to_lowercase()
}

/// Rang eines Namens für die Suche (`None` = passt nicht): 0 Anfang,
/// 1 Wortanfang, 2 irgendwo.
fn rang(name: &str, q: &str) -> Option<u8> {
    let n = klein(name);
    if n.starts_with(q) {
        Some(0)
    } else if n.split([' ', '-', '_']).any(|w| w.starts_with(q)) {
        Some(1)
    } else if n.contains(q) {
        Some(2)
    } else {
        None
    }
}

/// Passende Programme zu `eingabe` (leer: die zuletzt benutzten, aufgefüllt
/// mit den Programmen vom Desktop), höchstens [`MAX`].
pub fn treffer(eingabe: &str, alle: &[Anwendung], zuletzt: &[String]) -> Vec<Anwendung> {
    let q = klein(eingabe.trim());
    if q.is_empty() {
        let mut v: Vec<Anwendung> = zuletzt.iter().filter_map(|p| alle.iter().find(|a| a.programm == p).cloned()).collect();
        for a in alle.iter().filter(|a| a.auf_desktop) {
            if v.len() >= MAX {
                break;
            }
            if !v.iter().any(|b| b.programm == a.programm) {
                v.push(a.clone());
            }
        }
        v.truncate(MAX);
        return v;
    }
    let mut v: Vec<(u8, Anwendung)> = alle
        .iter()
        .filter_map(|a| {
            let r = [rang(a.name(), &q), rang(a.titel, &q), rang(a.titel_de, &q), rang(a.programm, &q).map(|r| r + 3)].into_iter().flatten().min()?;
            Some((r, a.clone()))
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| klein(a.1.name()).cmp(&klein(b.1.name()))));
    v.into_iter().take(MAX).map(|(_, a)| a).collect()
}

fn text(x: i32, y: i32, s: &str, farbe: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn kuerzen(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}..", s.chars().take(max.saturating_sub(2)).collect::<String>()) }
}

/// Letzte Treffer (Tests, Board-Log).
static ZULETZT: crate::Textmerker = crate::Textmerker::neu();

/// Programme der letzten Anzeige („rechner,uhr“) – Tests.
pub fn angezeigt() -> String {
    ZULETZT.holen()
}

/// Programm „@suche“.
pub fn programm() {
    let (bw, _) = crate::shell::bildschirm();
    let alle = anwendungen();
    let mut puffer = vec![0u8; 64];
    let mut feld = EditBox {
        width: (bw - 140) as u32,
        left: 8,
        top: 8,
        color: 0xFFFFFF,
        shift_color: 0x94AECE,
        focus_border_color: 0x3A7AC0,
        blur_border_color: 0x8A8A8A,
        text_color: 0x3000_0000,
        max: 40,
        text: puffer.as_mut_ptr(),
        mouse_variable: core::ptr::null_mut(),
        flags: 2,
        size: 0,
        pos: 0,
        offset: 0,
        cl_curs_x: 0,
        cl_curs_y: 0,
        shift: 0,
        shift_old: 0,
        height: 0,
        char_width: 0,
    };
    sys::maske(0x27);
    let mut liste: Vec<Anwendung> = Vec::new();
    let eingabe = |feld: &EditBox, puffer: &[u8]| String::from_utf8_lossy(&puffer[..feld.size as usize]).into_owned();
    let mut zuletzt_gezeichnet: Option<String> = None;
    let zeichnen_liste = |liste: &[Anwendung], leer: bool| {
        sys::rechteck(bw as u32, 39 << 16 | (HOEHE - 40) as u32, GRUND);
        if leer && liste.is_empty() {
            text(12, 50, t("No programs used yet", "Noch keine Programme benutzt"), 0x606060);
        } else if liste.is_empty() {
            text(12, 50, t("Nothing found", "Nichts gefunden"), 0x606060);
        }
        for (i, a) in liste.iter().enumerate() {
            let (x, y, w, h) = treffer_lage(i, bw);
            sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, TREFFER + i as u32, 0xE4E8EE);
            let g = 0xE4E8EE;
            bild_auf(&symbol(a.symbol, 32), x + 3, y + 1, |_, _| g);
            text(x + 38, y + 9, &kuerzen(a.name(), ((w - 40) / 8) as usize), 0x101010);
        }
        ZULETZT.setzen(&liste.iter().map(|a| a.programm).collect::<Vec<_>>().join(","));
    };
    loop {
        let jetzt = eingabe(&feld, &puffer);
        if zuletzt_gezeichnet.as_deref() != Some(jetzt.as_str()) {
            liste = treffer(&jetzt, &alle, &crate::konfig::zuletzt_benutzt());
            if zuletzt_gezeichnet.is_some() {
                zeichnen_liste(&liste, jetzt.trim().is_empty());
                // Review Z54: gezeichnet merken (sonst bei jedem Ereignis neu)
                zuletzt_gezeichnet = Some(jetzt.clone());
            }
        }
        match sys::warte_ereignis() {
            1 => {
                sys::neuzeichnen(1);
                sys::fenster(bw as u32 - 1, (HOEHE - 1) as u32, 0x01_000000 | GRUND, 0, Some(t("Search", "Suchen")));
                sys::rechteck(bw as u32, ((HOEHE - 1) as u32) << 16 | 1, 0x8A8A8A);
                edit_box_draw(&mut feld);
                crate::shell::knopf_mit_text(K_ZU, bw - 124, 3, 116, 34, 0xD8D8D8, t("Close", "Schliessen"), 0);
                zeichnen_liste(&liste, jetzt.trim().is_empty());
                sys::neuzeichnen(2);
                zuletzt_gezeichnet = Some(jetzt);
            }
            2 => {
                let k = sys::taste();
                if k & 0xFF != 3 && (k >> 8 & 0xFF) == 13 {
                    // Eingabe: ersten Treffer starten
                    if let Some(a) = liste.first() {
                        sys::textfeld_fokus(false);
                        sys::debug_text(&format!("Suche: {} startet (Eingabe)", a.programm));
                        crate::shell::starten(a.programm);
                        return;
                    }
                } else if k & 0xFF != 3 && (k >> 8 & 0xFF) == 27 {
                    sys::textfeld_fokus(false);
                    return;
                } else {
                    edit_box_key(&mut feld, k);
                }
            }
            3 => match sys::knopf_id() >> 8 {
                K_ZU | 1 => {
                    sys::textfeld_fokus(false);
                    return;
                }
                id if (TREFFER..TREFFER + MAX as u32).contains(&id) => {
                    if let Some(a) = liste.get((id - TREFFER) as usize) {
                        sys::textfeld_fokus(false);
                        sys::debug_text(&format!("Suche: {} startet", a.programm));
                        crate::shell::starten(a.programm);
                        return;
                    }
                }
                _ => {}
            },
            6 => edit_box_mouse(&mut feld),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(programm: &'static str, titel: &'static str, titel_de: &'static str, auf_desktop: bool) -> Anwendung {
        Anwendung { programm, titel, titel_de, symbol: 0, auf_desktop }
    }

    #[test]
    fn suche_nach_rang_und_sprachen() {
        let alle = [
            a("rechner", "Calculator", "Rechner", true),
            a("kalender", "Calendar", "Kalender", true),
            a("zahlenschieber", "Number Slide", "Zahlenschieber", false),
            a("uhr", "Clock", "Uhr", true),
            a("umrechner", "Unit converter", "Umrechner", false),
        ];
        let p = |v: Vec<Anwendung>| v.iter().map(|a| a.programm).collect::<Vec<_>>();
        // Anfang vor Teil: „ca“ → Calculator, Calendar (Anfang)
        assert_eq!(p(treffer("ca", &alle, &[])), ["rechner", "kalender"]);
        // deutscher Name findet auch in Englisch
        assert_eq!(p(treffer("rech", &alle, &[])), ["rechner", "umrechner"]);
        // Wortanfang: „slide“
        assert_eq!(p(treffer("SLIDE", &alle, &[])), ["zahlenschieber"]);
        assert!(treffer("xyz", &alle, &[]).is_empty());
        // leer: zuletzt benutzte zuerst, dann Desktop-Programme
        let z = ["umrechner".to_string(), "uhr".to_string()];
        assert_eq!(p(treffer(" ", &alle, &z)), ["umrechner", "uhr", "rechner", "kalender"]);
    }
}
