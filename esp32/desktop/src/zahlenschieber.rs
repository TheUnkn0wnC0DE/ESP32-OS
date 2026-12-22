//! Zahlenschieber: Schiebe-Puzzle auf 4 × 4 Feldern. Ein Wisch (oder eine
//! Pfeiltaste) schiebt alle Steine in eine Richtung; zwei gleiche Steine,
//! die aufeinandertreffen, verschmelzen zu ihrer Summe und bringen sie als
//! Punkte. Nach jedem Zug erscheint ein neuer Stein (2, selten 4). Ziel ist
//! der Stein 2048; danach geht es weiter, bis kein Zug mehr möglich ist.
//! Der Rekord bleibt in den Einstellungen gespeichert. Z43: „Zurück“ nimmt
//! den letzten Zug zurück (ein Schritt, wie üblich bei diesem Spiel).

use crate::schlange::{spielkarte, z_wert};
use crate::ui::{self, Art, Lage, Schrift, Zeichen};
use kern::grafik::Zeichner;
use kern::sprache::t;
use kern::sys;
use kern::thema::{Farben, Grundart, oldschool};

// Fenster (Bildschirmkoordinaten) – Arbeitsbereich 430 × 253
pub const FX: i32 = 100;
pub const FY: i32 = 4;
pub const FW: i32 = 440;
pub const FH: i32 = 306;

/// Spielfeld (Arbeitsbereich-Koordinaten)
pub const BX: i32 = 8;
pub const BY: i32 = 4;
pub const ZELLE: i32 = 54;
pub const LUECKE: i32 = 5;
pub const BRETT: i32 = 4 * ZELLE + 5 * LUECKE;
const FELD: Lage = (BX, BY, BRETT, BRETT);
/// Ecken von Spielfeld und Steinen
const ECKE: i32 = 14;
const STEIN_ECKE: i32 = 10;
/// Spalte rechts: Punkte und Rekord, Hinweis, unten die beiden Knöpfe
const SX: i32 = BX + BRETT + 16;
const SW: i32 = FW - 10 - SX - 8;
/// Knopf „Neues Spiel“
const NEU: Lage = (SX, BY + BRETT - 96, SW, 44);
pub const K_NEU: u32 = 10;
/// Z43: Knopf „Zug zurück“ darunter
const ZURUECK: Lage = (SX, BY + BRETT - 44, SW, 44);
pub const K_ZURUECK: u32 = 11;
pub const ZIEL: u32 = 2048;

/// Zugrichtung (wohin die Steine rutschen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Richtung {
    Links,
    Rechts,
    Hoch,
    Runter,
}

/// Spielstand (ohne Oberfläche – auch für Tests).
pub struct Spiel {
    pub feld: [[u32; 4]; 4],
    pub punkte: u32,
    pub gewonnen: bool,
    zufall: u32,
    /// Z43: Stand vor dem letzten Zug (Feld, Punkte, gewonnen)
    vorher: Option<([[u32; 4]; 4], u32, bool)>,
}

impl Spiel {
    /// Neues Spiel mit zwei Startsteinen; `saat` ≠ 0 für den Zufall.
    pub fn neu(saat: u32) -> Spiel {
        let mut s = Spiel { feld: [[0; 4]; 4], punkte: 0, gewonnen: false, zufall: saat.max(1), vorher: None };
        s.stein_setzen();
        s.stein_setzen();
        s
    }

    fn zufall(&mut self) -> u32 {
        // xorshift32
        let mut x = self.zufall;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.zufall = x;
        x
    }

    /// Neuen Stein (90 % eine 2, sonst eine 4) auf ein zufälliges freies Feld.
    pub fn stein_setzen(&mut self) -> bool {
        let frei: Vec<(usize, usize)> = (0..16).map(|i| (i / 4, i % 4)).filter(|&(y, x)| self.feld[y][x] == 0).collect();
        if frei.is_empty() {
            return false;
        }
        let (y, x) = frei[self.zufall() as usize % frei.len()];
        self.feld[y][x] = if self.zufall() % 10 == 0 { 4 } else { 2 };
        true
    }

    /// Eine Reihe nach links schieben und verschmelzen; liefert die Punkte.
    fn reihe_schieben(r: &mut [u32; 4]) -> u32 {
        let steine: Vec<u32> = r.iter().copied().filter(|&v| v != 0).collect();
        let mut neu = Vec::with_capacity(4);
        let mut punkte = 0;
        let mut i = 0;
        while i < steine.len() {
            if i + 1 < steine.len() && steine[i] == steine[i + 1] {
                neu.push(steine[i] * 2);
                punkte += steine[i] * 2;
                i += 2;
            } else {
                neu.push(steine[i]);
                i += 1;
            }
        }
        neu.resize(4, 0);
        r.copy_from_slice(&neu);
        punkte
    }

    /// Zug ohne neuen Stein; liefert, ob sich etwas bewegt hat.
    pub fn schieben(&mut self, r: Richtung) -> bool {
        let vorher = self.feld;
        for i in 0..4 {
            // Reihe so auslesen, dass die Zielseite vorne liegt
            let pos = |j: usize| match r {
                Richtung::Links => (i, j),
                Richtung::Rechts => (i, 3 - j),
                Richtung::Hoch => (j, i),
                Richtung::Runter => (3 - j, i),
            };
            let mut reihe = [0; 4];
            for (j, v) in reihe.iter_mut().enumerate() {
                let (y, x) = pos(j);
                *v = self.feld[y][x];
            }
            self.punkte += Self::reihe_schieben(&mut reihe);
            for (j, v) in reihe.iter().enumerate() {
                let (y, x) = pos(j);
                self.feld[y][x] = *v;
            }
        }
        if self.feld.iter().flatten().any(|&v| v >= ZIEL) {
            self.gewonnen = true;
        }
        self.feld != vorher
    }

    /// Ganzer Zug: schieben und, wenn sich etwas bewegt hat, neuer Stein.
    pub fn zug(&mut self, r: Richtung) -> bool {
        let alt = (self.feld, self.punkte, self.gewonnen);
        let bewegt = self.schieben(r);
        if bewegt {
            self.vorher = Some(alt);
            self.stein_setzen();
        }
        bewegt
    }

    /// Z43: letzten Zug zurücknehmen (nur einen Schritt).
    pub fn zurueck(&mut self) -> bool {
        let Some((feld, punkte, gewonnen)) = self.vorher.take() else { return false };
        (self.feld, self.punkte, self.gewonnen) = (feld, punkte, gewonnen);
        true
    }

    /// Kein Zug mehr möglich (voll und keine gleichen Nachbarn)?
    pub fn vorbei(&self) -> bool {
        let f = &self.feld;
        !(0..4).any(|y| (0..4).any(|x| f[y][x] == 0 || (x < 3 && f[y][x] == f[y][x + 1]) || (y < 3 && f[y][x] == f[y + 1][x])))
    }

    pub fn groesster(&self) -> u32 {
        self.feld.iter().flatten().copied().max().unwrap_or(0)
    }
}

static ZULETZT: crate::Textmerker = crate::Textmerker::neu();
static ZUEGE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Stellung für das erste Spiel (nur Tests; 0 = gewöhnlicher Anfang): je
/// Feld 4 Bit, die Zweierpotenz des Steins, oben links zuerst.
pub static START: [core::sync::atomic::AtomicU32; 2] = [const { core::sync::atomic::AtomicU32::new(0) }; 2];

/// Anzahl Züge, die etwas bewegt haben (seit dem Start des Systems) – Tests.
pub fn zuege() -> u32 {
    ZUEGE.load(core::sync::atomic::Ordering::Relaxed)
}

/// Letzter Stand als Text („Punkte 12, grösster 8“) – für Tests/Board-Log.
pub fn zuletzt() -> String {
    ZULETZT.holen()
}

/// Farbe von Stein und Zahl: je höher, desto kräftiger – Blau, Grün,
/// Violett, über dem Ziel Gold. 2 und 4 sind helle bzw. dunkle Steine.
fn farben(v: u32, dunkel: bool) -> (u32, u32) {
    match v {
        2 if dunkel => (0x34425E, 0xF4F6FA),
        4 if dunkel => (0x445C8C, 0xF4F6FA),
        2 => (0xFFFFFF, 0x101624),
        4 => (0xD5E5FC, 0x101624),
        8 => (0x9CC8F6, 0x101624),
        16 => (0x4C8FE2, 0xFFFFFF),
        32 => (0x2A6FD6, 0xFFFFFF),
        64 => (0x2250A8, 0xFFFFFF),
        128 => (0x7FD3AF, 0x101624),
        256 => (0x279A6B, 0xFFFFFF),
        512 => (0x17744E, 0xFFFFFF),
        1024 => (0x8F6BDD, 0xFFFFFF),
        2048 => (0x6B3FCB, 0xFFFFFF),
        _ => (0xE9B540, 0x101624),
    }
}

/// Mitte des Felds (Zeile, Spalte) – für Tests.
pub fn feld_mitte(y: usize, x: usize) -> (i32, i32) {
    (BX + LUECKE + x as i32 * (ZELLE + LUECKE) + ZELLE / 2, BY + LUECKE + y as i32 * (ZELLE + LUECKE) + ZELLE / 2)
}

/// Spielfeld: vertiefte Platte, darin die Steine.
fn brett_malen(z: &mut Zeichner<'_>, f: &Farben, s: &Spiel, zahlen: &[String]) {
    kern::fenster::grund_malen(z, FELD, Grundart::Grund);
    ui::z_schleier(z, FELD, ECKE, f.fuellung);
    for (i, zahl) in zahlen.iter().enumerate() {
        let v = s.feld[i / 4][i % 4];
        let (mx, my) = feld_mitte(i / 4, i % 4);
        let l = (mx - ZELLE / 2, my - ZELLE / 2, ZELLE, ZELLE);
        if v == 0 {
            ui::z_schleier(z, l, STEIN_ECKE, if f.dunkel { (0x060B16, 72) } else { (f.text, 10) });
            continue;
        }
        let (farbe, schrift) = farben(v, f.dunkel);
        ui::z_perle(z, l, STEIN_ECKE, (farbe, 256));
        // so gross, wie die Zahl hineinpasst
        let platz = ZELLE - 6;
        let gross = if oldschool() { Schrift::Riesig } else { Schrift::Gross };
        let stil = [gross, Schrift::Titel, Schrift::TextFett].into_iter().find(|&t| kern::glatt::breite(t, zahl) <= platz).unwrap_or(Schrift::KleinFett);
        ui::z_mitte(z, l.0, my, ZELLE, stil, zahl, schrift);
    }
}

/// Was sich mit jedem Zug ändert: Spielfeld, Punkte, Hinweis, „Zug zurück“.
fn stand_zeichnen(s: &Spiel, rekord: u32) {
    let f = ui::farben();
    let zahlen: Vec<String> = s.feld.iter().flatten().map(u32::to_string).collect();
    let (punkte, best) = (s.punkte.to_string(), rekord.max(s.punkte).to_string());
    let (hinweis, farbe) = if s.gewonnen {
        (t("2048 reached! Keep going as long as you can.", "2048 erreicht! Weiter, solange es geht."), f.gruen)
    } else {
        (t("Swipe to join equal numbers.\nGoal: 2048", "Wischen verbindet gleiche Zahlen.\nZiel: 2048"), f.text2)
    };
    let zeilen = kern::glatt::umbrechen(Schrift::Klein, hinweis, SW);
    let b = (SW - 8) / 2;
    ui::grund((SX, BY, SW, NEU.1 - BY - 4));
    ui::grund(ZURUECK);
    sys::malen(|z| {
        brett_malen(z, f, s, &zahlen);
        z_wert(z, f, (SX, BY, b), t("Score", "Punkte"), &punkte);
        z_wert(z, f, (SX + b + 8, BY, b), t("Best", "Rekord"), &best);
        for (i, zeile) in zeilen.iter().enumerate() {
            ui::z_text(z, SX, BY + 64 + i as i32 * 18, SW, Schrift::Klein, zeile, farbe);
        }
        ui::z_knopf(z, f, ZURUECK, if s.vorher.is_some() { Art::Normal } else { Art::Aus }, Some(Zeichen::Rueckgaengig), t("Undo move", "Zug zurück"));
    });
    ZULETZT.setzen(&format!("Punkte {}, grösster {}{}, Feld {}", s.punkte, s.groesster(), if s.vorbei() { ", vorbei" } else { "" }, zahlen.join(".")));
}

fn zeichnen(s: &Spiel, rekord: u32, neuer_rekord: bool) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xE8EAEE, 0, Some(t("Number Slide", "Zahlenschieber")));
    ui::seite();
    stand_zeichnen(s, rekord);
    ui::knopf(K_NEU, NEU, Art::Normal, t("New game", "Neues Spiel"));
    // immer da: ob es einen Zug zurück gibt, zeigt nur seine Farbe
    ui::ziel(K_ZURUECK, ZURUECK);
    if s.vorbei() {
        let zeile = if neuer_rekord {
            format!("{}: {}", t("New best", "Neuer Rekord"), s.punkte)
        } else {
            format!("{} {}", s.punkte, t("points", "Punkte"))
        };
        spielkarte(K_NEU, FELD, ECKE, t("No moves left", "Kein Zug mehr"), &zeile, t("Play again", "Nochmal"));
    }
    sys::neuzeichnen(2);
}

/// Programm „zahlenschieber“.
pub fn programm() {
    let mut s = Spiel::neu(sys::zeitzaehler() ^ 0x9E37_79B9);
    let start = START.each_ref().map(|a| a.swap(0, core::sync::atomic::Ordering::Relaxed));
    if start != [0; 2] {
        for i in 0..16 {
            let potenz = start[i / 8] >> (28 - i % 8 * 4) & 15;
            s.feld[i / 4][i % 4] = if potenz == 0 { 0 } else { 1 << potenz };
        }
    }
    // Rekord: gespeichert wird er nur bei Spielende, neuem Spiel und
    // Schliessen (nicht nach jedem Zug – schont den Flash)
    let mut rekord = crate::konfig::rekord_zahlenschieber();
    let rekord_sichern = |s: &Spiel, rekord: u32| {
        if s.punkte >= rekord && s.punkte > crate::konfig::rekord_zahlenschieber() {
            crate::konfig::rekord_zahlenschieber_setzen(s.punkte);
        }
    };
    // Wischen kommt als Scrollen (37.7) – ein Zug je Wisch: nach dem Zug
    // ruhen weitere Schritte, bis 0,3 s lang keiner mehr kam
    sys::maske(0xC000_0027);
    let mut wisch_t = 0u32;
    let mut wisch_fertig = false;
    let mut neuer_rekord = false;
    let zug = |s: &mut Spiel, r: Richtung, rekord: &mut u32, neuer_rekord: &mut bool| {
        if s.zug(r) {
            ZUEGE.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            *rekord = (*rekord).max(s.punkte);
            if s.vorbei() {
                *neuer_rekord = s.punkte > crate::konfig::rekord_zahlenschieber();
                rekord_sichern(s, *rekord);
                zeichnen(s, *rekord, *neuer_rekord);
            } else {
                stand_zeichnen(s, *rekord);
            }
            sys::debug_text(&format!("Zahlenschieber: {r:?} → {}", zuletzt()));
        }
    };
    loop {
        match sys::warte_ereignis() {
            1 => zeichnen(&s, rekord, neuer_rekord),
            2 => loop {
                let c = sys::taste();
                if c & 0xFF == 1 {
                    break;
                }
                let r = match (c >> 8) & 0xFF {
                    0xB0 => Richtung::Links,
                    0xB3 => Richtung::Rechts,
                    0xB2 => Richtung::Hoch,
                    0xB1 => Richtung::Runter,
                    _ => continue,
                };
                zug(&mut s, r, &mut rekord, &mut neuer_rekord);
            },
            3 => match sys::knopf_id() >> 8 {
                1 => {
                    rekord_sichern(&s, rekord);
                    return;
                }
                K_ZURUECK => {
                    let vorbei = s.vorbei();
                    if s.zurueck() {
                        // die Karte vom Spielende muss weg
                        if vorbei {
                            zeichnen(&s, rekord, false);
                        } else {
                            stand_zeichnen(&s, rekord);
                        }
                        sys::debug_text(&format!("Zahlenschieber: zurück → {}", zuletzt()));
                    }
                }
                K_NEU => {
                    rekord_sichern(&s, rekord);
                    s = Spiel::neu(sys::zeitzaehler() ^ s.punkte.wrapping_mul(2_654_435_761));
                    zeichnen(&s, rekord, false);
                }
                _ => {}
            },
            6 => {
                let w = sys::maus(7);
                let (sx, sy) = ((w >> 16) as i16 as i32, w as i16 as i32);
                if sx == 0 && sy == 0 {
                    continue;
                }
                let jetzt = sys::zeitzaehler();
                if jetzt.wrapping_sub(wisch_t) > 30 {
                    wisch_fertig = false;
                }
                wisch_t = jetzt;
                if wisch_fertig {
                    continue;
                }
                wisch_fertig = true;
                // Scrollrichtung ist der Fingerbewegung entgegengesetzt
                let r = if sx.abs() > sy.abs() {
                    if sx < 0 { Richtung::Rechts } else { Richtung::Links }
                } else if sy < 0 {
                    Richtung::Runter
                } else {
                    Richtung::Hoch
                };
                zug(&mut s, r, &mut rekord, &mut neuer_rekord);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn zug_zurueck() {
        use super::{Richtung, Spiel};
        let mut s = Spiel::neu(5);
        let alt = (s.feld, s.punkte);
        assert!(!s.zurueck(), "vor dem ersten Zug nichts");
        let r = [Richtung::Links, Richtung::Rechts, Richtung::Hoch, Richtung::Runter].into_iter().find(|&r| s.zug(r)).unwrap();
        assert_ne!(s.feld, alt.0, "Zug {r:?}");
        assert!(s.zurueck());
        assert_eq!((s.feld, s.punkte), alt);
        assert!(!s.zurueck(), "nur ein Schritt");
    }

    use super::*;

    fn reihe(v: [u32; 4]) -> ([u32; 4], u32) {
        let mut r = v;
        let p = Spiel::reihe_schieben(&mut r);
        (r, p)
    }

    #[test]
    fn verschmelzen() {
        assert_eq!(reihe([2, 2, 0, 0]), ([4, 0, 0, 0], 4));
        assert_eq!(reihe([2, 2, 2, 2]), ([4, 4, 0, 0], 8), "jeder Stein verschmilzt nur einmal je Zug");
        assert_eq!(reihe([2, 2, 2, 0]), ([4, 2, 0, 0], 4), "vorne zuerst");
        assert_eq!(reihe([0, 4, 0, 4]), ([8, 0, 0, 0], 8));
        assert_eq!(reihe([4, 2, 2, 4]), ([4, 4, 4, 0], 4));
        assert_eq!(reihe([2, 4, 8, 16]), ([2, 4, 8, 16], 0));
    }

    #[test]
    fn richtungen_und_ende() {
        let mut s = Spiel::neu(7);
        s.feld = [[2, 0, 0, 2], [0, 0, 0, 0], [0, 0, 0, 0], [4, 0, 0, 0]];
        assert!(s.schieben(Richtung::Rechts));
        assert_eq!(s.feld[0], [0, 0, 0, 4]);
        assert_eq!(s.punkte, 4);
        assert!(s.schieben(Richtung::Runter));
        assert_eq!(s.feld[3], [0, 0, 0, 8], "beide 4er der rechten Spalte verschmelzen unten");
        assert!(s.schieben(Richtung::Links));
        assert_eq!(s.feld[3], [8, 0, 0, 0]);
        assert!(s.schieben(Richtung::Hoch));
        assert_eq!(s.feld[0], [8, 0, 0, 0]);
        assert!(!s.schieben(Richtung::Hoch), "nichts bewegt");
        assert_eq!(s.punkte, 12);
        // Zug setzt einen neuen Stein
        assert!(s.zug(Richtung::Rechts));
        assert_eq!(s.feld.iter().flatten().filter(|&&v| v != 0).count(), 2);
        // volles Brett ohne gleiche Nachbarn: vorbei
        s.feld = [[2, 4, 2, 4], [4, 2, 4, 2], [2, 4, 2, 4], [4, 2, 4, 2]];
        assert!(s.vorbei());
        s.feld[3][3] = 4;
        assert!(!s.vorbei());
        // 2048 erreicht
        s.feld = [[1024, 1024, 0, 0], [0; 4], [0; 4], [0; 4]];
        s.schieben(Richtung::Links);
        assert!(s.gewonnen);
    }

    #[test]
    fn neue_steine_nur_2_und_4() {
        let mut s = Spiel::neu(12345);
        for _ in 0..14 {
            s.stein_setzen();
        }
        assert!(s.feld.iter().flatten().all(|&v| v == 2 || v == 4));
        assert!(!s.stein_setzen(), "Brett voll");
    }
}
