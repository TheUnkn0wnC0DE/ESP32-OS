//! Benachrichtigung „@notify“ wie in KolibriOS (`programs/system/notify3`):
//! kleines Fenster oben rechts mit Symbol und Text; schliesst sich nach
//! 4 s oder beim Antippen. KolibriOS-Programme rufen es so auf:
//! `_ksys_exec("/sys/@notify", "'Text' -I")`.
//!
//! Aufruf (readme von notify3): `Text`, `"Text" -Schalter` oder
//! `'Text' -Schalter`; im Text `\"`, `\'` und `\n` (neue Zeile).
//! Schalter: d = schliesst sich nicht selbst, c = nicht durch Antippen,
//! t = erste Zeile ist der Titel, p = Fortschrittsbalken (fehlt: der
//! Steuerkanal dafür ist nicht nachgebaut, Abweichung Z3), Symbole
//! A E W O N I F C M D S.

use crate::shell::bildschirm;
use crate::ui::{self, Schrift, Zeichen};
use kern::sys;
use std::sync::Mutex;

/// Belegte Plätze (Prozess, Platz): mehrere Meldungen stehen untereinander.
/// Z18: mit der pid – Plätze von Meldungen, die es nicht mehr gibt (von
/// aussen beendet), werden beim nächsten Start frei. Vorher ein Bitfeld, das
/// nur zurückgesetzt wurde, wenn kein Meldungsfenster offen war: zwei
/// Meldungen kurz nacheinander lagen dann auf demselben Platz.
static PLAETZE: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

/// Platz für die Meldung `pid` belegen (der kleinste freie).
///
/// Z71: Die Prozessliste erst unter der Sperre holen – sonst fehlt darin
/// eine Meldung, die ihren Platz gerade eben belegt hat, und verliert ihn
/// wieder. Beendete Meldungen stehen noch in der Liste, bis der Kern sie
/// aufräumt (`endet`): Ihr Platz ist frei, sonst rutschen neue Meldungen
/// immer tiefer und liegen am unteren Rand aufeinander.
fn platz_belegen(pid: u32) -> u32 {
    kern::kern_abschnitt(|| {
        let mut v = PLAETZE.lock().unwrap_or_else(|e| e.into_inner());
        let laufend: Vec<u32> = kern::liste().iter().filter(|p| p.name == "@notify" && !p.endet).map(|p| p.pid).collect();
        v.retain(|(p, _)| laufend.contains(p) && *p != pid);
        let frei = (0..).find(|n| !v.iter().any(|(_, k)| k == n)).unwrap_or(0);
        v.push((pid, frei));
        frei
    })
}

/// Z90: gezeigte Meldungen, die neuste zuerst – für die Liste in den
/// Schnelleinstellungen. Inhalt nur im Kern-Abschnitt anlegen (System-Heap).
static VERLAUF: Mutex<Vec<Eintrag>> = Mutex::new(Vec::new());
/// So viele bleiben.
const VERLAUF_MAX: usize = 20;
/// Noch nicht in der Liste angesehen (Punkt bei der Uhr der Taskleiste).
pub static UNGELESEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[derive(Clone, Debug, PartialEq)]
pub struct Eintrag {
    /// Sekunden seit 1970 (UTC)
    pub zeit: i64,
    pub symbol: Option<char>,
    pub titel: String,
    pub text: String,
}

fn merken(n: &Notiz) {
    let e = Eintrag { zeit: kern::zeit::unix(), symbol: n.symbol, titel: n.ganz.0.clone(), text: n.ganz.1.clone() };
    kern::kern_abschnitt(|| {
        let mut v = VERLAUF.lock().unwrap_or_else(|e| e.into_inner());
        v.insert(0, e.clone());
        v.truncate(VERLAUF_MAX);
    });
    UNGELESEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// Kopie der Liste im Heap des Aufrufers.
pub fn verlauf() -> Vec<Eintrag> {
    crate::shell::sperre_vorbereiten(&VERLAUF);
    kern::geschuetzt(|| VERLAUF.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

pub fn verlauf_leeren() {
    kern::kern_abschnitt(|| *VERLAUF.lock().unwrap_or_else(|e| e.into_inner()) = Vec::new());
    UNGELESEN.store(0, core::sync::atomic::Ordering::Relaxed);
}

fn platz_freigeben(pid: u32) {
    kern::kern_abschnitt(|| PLAETZE.lock().unwrap_or_else(|e| e.into_inner()).retain(|(p, _)| *p != pid));
}
const BREITE: i32 = 300;
/// Höhe eines Platzes (Abstand zur nächsten Meldung).
const PLATZ_H: i32 = 84;
/// Zeichen je Zeile (Text ab x = 56, 8 Bildpunkte je Zeichen).
const ZEICHEN: usize = 29;
/// Selbst schliessen nach (Hundertstel).
const ZU_NACH: u32 = 400;

#[derive(Debug, Default, PartialEq)]
pub struct Notiz {
    pub zeilen: Vec<String>,
    /// Titel und Text ohne Umbruch (für die Liste der Mitteilungen)
    pub ganz: (String, String),
    /// erste Zeile als Titel (fett)
    pub titel: bool,
    /// schliesst sich nicht selbst (d)
    pub bleibt: bool,
    /// schliesst sich nicht beim Antippen (c)
    pub klick_fest: bool,
    pub symbol: Option<char>,
}

/// Aufruf zerlegen (Format von notify3).
pub fn zerlegen(a: &str) -> Notiz {
    let a = a.trim();
    let mut n = Notiz::default();
    let (text, rest) = match a.chars().next() {
        Some(q @ ('"' | '\'')) => {
            let mut t = String::new();
            let mut ende = a.len();
            let mut it = a[1..].char_indices();
            while let Some((i, c)) = it.next() {
                match c {
                    '\\' => match it.next() {
                        Some((_, 'n')) => t.push('\n'),
                        Some((_, c)) => t.push(c),
                        None => {}
                    },
                    c if c == q => {
                        ende = 1 + i + 1;
                        break;
                    }
                    c => t.push(c),
                }
            }
            (t, &a[ende..])
        }
        _ => (a.replace("\\n", "\n"), ""),
    };
    for w in rest.split_whitespace() {
        let Some(s) = w.strip_prefix('-') else { continue };
        for c in s.chars() {
            match c {
                'd' => n.bleibt = true,
                'c' => n.klick_fest = true,
                't' => n.titel = true,
                'A' | 'E' | 'W' | 'O' | 'N' | 'I' | 'F' | 'C' | 'M' | 'D' | 'S' => n.symbol = Some(c),
                _ => {}
            }
        }
    }
    // „-dc“ schliesst im Original nur der Steuerkanal, den es hier nicht
    // gibt (Abweichung Z3) – Antippen schliesst dann trotzdem
    if n.bleibt && n.klick_fest {
        n.klick_fest = false;
    }
    let (titel, rest) = match text.split_once('\n') {
        Some((t, r)) if n.titel => (t, r),
        _ => (text.as_str(), ""),
    };
    n.ganz = (titel.replace('\n', " "), rest.replace('\n', " "));
    // Zeilen umbrechen (an Wortgrenzen, sonst hart)
    for absatz in text.split('\n') {
        let mut z = String::new();
        for wort in absatz.split(' ') {
            if !z.is_empty() && z.chars().count() + 1 + wort.chars().count() > ZEICHEN {
                n.zeilen.push(std::mem::take(&mut z));
            }
            if !z.is_empty() {
                z.push(' ');
            }
            z.push_str(wort);
            while z.chars().count() > ZEICHEN {
                let rest: String = z.chars().skip(ZEICHEN).collect();
                n.zeilen.push(z.chars().take(ZEICHEN).collect());
                z = rest;
            }
        }
        n.zeilen.push(z);
    }
    n
}

/// Farbe und Zeichen des Symbols.
pub(crate) fn symbol(s: char) -> (u32, Zeichen) {
    let f = ui::farben();
    match s {
        'I' => (kern::thema::akzent(), Zeichen::Info),
        'E' => (f.rot, Zeichen::Warnung),
        'W' => (0xD9822B, Zeichen::Warnung),
        'O' => (f.gruen, Zeichen::Haken),
        'N' => (kern::thema::akzent(), Zeichen::Funk),
        'F' => (0xC79A2E, Zeichen::Ordner),
        'M' => (0x6A5AC8, Zeichen::Teilen),
        'D' => (f.gruen, Zeichen::Laden),
        'S' => (0x9A4AB0, Zeichen::Lautsprecher),
        'C' => (0x6A7080, Zeichen::Zahnrad),
        _ => (0x6A7080, Zeichen::Glocke),
    }
}

/// Zeilenabstand des Textes.
const ZEILE: i32 = 18;

fn hoehe(n: &Notiz) -> i32 {
    (26 + n.zeilen.len() as i32 * ZEILE).clamp(56, 4 * PLATZ_H)
}

/// Meldung als Glasplatte; `k` = was darunter liegt.
fn zeichnen(n: &Notiz, x: i32, y: i32, k: Option<&kern::glas::Kulisse>) {
    let h = hoehe(n);
    let f = ui::farben();
    sys::neuzeichnen(1);
    // Stil 1: nur der Bereich, gezeichnet wird alles selbst
    sys::fenster((x as u32) << 16 | (BREITE - 1) as u32, (y as u32) << 16 | (h - 1) as u32, 0x01 << 24, 0, None);
    // Titel mit dem Text (für Tests und den Task-Manager); „@“ hält die
    // Meldung aus der Taskleiste
    sys::titel(&format!("@notify: {}", n.zeilen.join(" ")));
    if kern::thema::oldschool() {
        crate::alt::notiz_zeichnen(&n.zeilen, n.titel, n.symbol, BREITE, h);
        sys::neuzeichnen(2);
        return;
    }
    sys::malen(|z| {
        match k {
            Some(k) => k.einsetzen(z, (0, 0, BREITE, h), (x, y)),
            None => z.fuellen565(0, 0, BREITE, h, kern::grafik::zu565(f.grund)),
        }
        ui::z_glas(z, (0, 0, BREITE, h), 20, &f.feld, k, (x, y), false);
        let tx = if let Some(s) = n.symbol {
            let (farbe, zeichen) = symbol(s);
            ui::z_schleier(z, (12, 12, 32, 32), 16, (farbe, 256));
            ui::z_zeichen(z, 28, 28, 20, zeichen, 0xFFFFFF);
            54
        } else {
            16
        };
        // eine Zeile steht mittig neben dem Symbol
        let oben = (h - n.zeilen.len() as i32 * ZEILE) / 2 + ZEILE / 2;
        for (i, s) in n.zeilen.iter().enumerate() {
            let stil = if i == 0 && n.titel { Schrift::KleinFett } else { Schrift::Klein };
            ui::z_text(z, tx, oben + i as i32 * ZEILE, BREITE - tx - 12, stil, s, f.text);
        }
    });
    sys::neuzeichnen(2);
}

/// Programm „@notify“ (Parameter wie notify3).
pub fn programm() {
    let n = zerlegen(&kern::argumente());
    if n.zeilen.iter().all(|z| z.trim().is_empty()) {
        sys::ende();
    }
    merken(&n);
    let pid = kern::eigene_pid().unwrap_or(0);
    let platz = platz_belegen(pid);
    let (sw, sh) = bildschirm();
    let x = sw - BREITE - 8;
    let y = (8 + platz as i32 * PLATZ_H).min(sh - crate::shell::LEISTE_H - hoehe(&n)).max(0);
    let start = sys::zeitzaehler();
    sys::maske(0x27);
    let k = if kern::thema::oldschool() { None } else { sys::unterlage(x, y, BREITE, hoehe(&n), 14) };
    let mut erst = true;
    loop {
        match sys::warte_ereignis_max(10) {
            1 => {
                zeichnen(&n, x, y, k.as_ref());
                // erst jetzt gibt es das Fenster (vorher tat das nichts, und
                // die Meldung lag unter der App-Übersicht oder verschwand
                // hinter dem nächsten Fenster). Im Stil „KolibriOS“ bleibt es
                // wie früher: auf Ebene 0 färbt der Kern sie dunkel um.
                if core::mem::take(&mut erst) && !kern::thema::oldschool() {
                    sys::fensterebene(2, u32::MAX, 1);
                }
            }
            6 if !n.klick_fest => {
                // Antippen im Fenster schliesst – auch ein kurzer Tipp, der
                // schon vorbei ist (Bit 8: gedrückt seit dem letzten Lesen)
                let tasten = sys::maus(3);
                let p = sys::maus(1);
                let (mx, my) = ((p >> 16) as i16 as i32, p as i16 as i32);
                if tasten & (1 | 1 << 8) != 0 && (0..BREITE).contains(&mx) && (0..hoehe(&n)).contains(&my) {
                    break;
                }
            }
            _ => {}
        }
        if !n.bleibt && sys::zeitzaehler().wrapping_sub(start) >= ZU_NACH {
            break;
        }
    }
    platz_freigeben(pid);
    sys::ende();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aufruf_wie_notify3() {
        let n = zerlegen("'Copied to clipboard!' -I");
        assert_eq!(n.zeilen, ["Copied to clipboard!"]);
        assert_eq!(n.symbol, Some('I'));
        assert!(!n.bleibt && !n.klick_fest && !n.titel);
        let n = zerlegen(r#""Titel\nZeile mit \"Zitat\" und \'x\'" -tcE"#);
        assert_eq!(n.zeilen, ["Titel", "Zeile mit \"Zitat\" und 'x'"]);
        assert!(n.titel && !n.bleibt && n.klick_fest);
        assert_eq!(n.symbol, Some('E'));
        // ohne Anführungszeichen: ganzer Text, keine Schalter
        assert_eq!(zerlegen("Hallo Welt").zeilen, ["Hallo Welt"]);
        // langer Text wird umbrochen, überlanges Wort hart
        let n = zerlegen("'eins zwei drei vier fünf sechs sieben acht neun zehn' -O");
        assert!(n.zeilen.len() == 2 && n.zeilen.iter().all(|z| z.chars().count() <= ZEICHEN), "{:?}", n.zeilen);
        let n = zerlegen(&format!("'{}'", "x".repeat(70)));
        assert_eq!(n.zeilen.iter().map(|z| z.chars().count()).collect::<Vec<_>>(), [29, 29, 12]);
        // in der Liste steht der Name an einem Stück
        let n = zerlegen("\"Datei empfangen\\nFamilienfoto_Weihnachten_2026_Bern.jpg\" -tD");
        assert_eq!(n.ganz, ("Datei empfangen".into(), "Familienfoto_Weihnachten_2026_Bern.jpg".into()));
        assert_eq!(zerlegen("eins\\nzwei").ganz, ("eins zwei".into(), String::new()));
        // -dc: ohne Steuerkanal bliebe die Meldung für immer → Antippen geht
        let n = zerlegen("'x' -dc");
        assert!(n.bleibt && !n.klick_fest);
    }
}
