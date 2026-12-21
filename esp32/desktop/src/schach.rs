//! Z63: Schach gegen den Computer.
//!
//! Figur antippen (die Zielfelder erscheinen als Punkte), Zielfeld antippen.
//! Alle Regeln: Rochade, en passant, Umwandlung (Auswahl im Menü), Schach,
//! Matt, Patt, 50-Züge-Regel, dreifache Wiederholung, zu wenig Material.
//! Drei Stufen (Suchtiefe 1, 2, 3 Halbzüge mit Alpha-Beta und Schlagzug-
//! Suche), Farbe wählbar (das Brett dreht sich), „Zurück“ nimmt den eigenen
//! Zug samt Antwort zurück. Die Partie wird nach jedem Zug gespeichert
//! (Schlüssel `schach`: Stufe;Farbe;FEN) und beim nächsten Start
//! fortgesetzt. Der Zuggenerator ist mit Perft gegen die bekannten Zahlen
//! geprüft (Startstellung, „Kiwipete“, Stellungen 3 und 5).

use kern::sprache::t;
use kern::sys;

pub const FX: i32 = 10;
pub const FY: i32 = 4;
pub const FW: i32 = 620;
pub const FH: i32 = 306;
/// Brett (Arbeitsbereich): links die Reihenzahlen, unten die Linien.
pub const BX: i32 = 22;
pub const BY: i32 = 2;
pub const ZELLE: i32 = 29;
const SX: i32 = BX + 8 * ZELLE + 18;
const SW: i32 = FW - 10 - SX - 6;
const KH: i32 = 36;
pub const K_NEU: u32 = 10;
pub const K_STUFE: u32 = 11;
pub const K_FARBE: u32 = 12;
pub const K_ZURUECK: u32 = 13;
const KNOPF_Y: i32 = 136;

pub const BAUER: i8 = 1;
pub const SPRINGER: i8 = 2;
pub const LAEUFER: i8 = 3;
pub const TURM: i8 = 4;
pub const DAME: i8 = 5;
pub const KOENIG: i8 = 6;

const WK: u8 = 1;
const WD: u8 = 2;
const SK: u8 = 4;
const SD: u8 = 8;

pub const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const MATT: i32 = 100_000;

/// Ein Zug: von, nach (0 = a1 … 63 = h8), Umwandlung (Figurtyp oder 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zug {
    pub von: u8,
    pub nach: u8,
    pub umw: i8,
}

/// Stellung. Felder: positiv = Weiss, negativ = Schwarz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stellung {
    pub f: [i8; 64],
    pub weiss: bool,
    pub rochade: u8,
    /// En-passant-Zielfeld.
    pub ep: Option<u8>,
    pub halbzuege: u16,
    pub zug_nr: u16,
}

pub fn feld_name(s: u8) -> String {
    format!("{}{}", (b'a' + s % 8) as char, s / 8 + 1)
}

fn feld_lesen(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    (b.len() == 2 && (b'a'..=b'h').contains(&b[0]) && (b'1'..=b'8').contains(&b[1])).then(|| (b[1] - b'1') * 8 + (b[0] - b'a'))
}

const FIGUR_ZEICHEN: &[u8] = b".pnbrqk";

impl Stellung {
    pub fn start() -> Stellung {
        Stellung::aus_fen(START).expect("Startstellung")
    }

    pub fn aus_fen(fen: &str) -> Option<Stellung> {
        let mut t = fen.split_whitespace();
        let mut f = [0i8; 64];
        let (mut r, mut c) = (7i32, 0i32);
        for ch in t.next()?.chars() {
            match ch {
                '/' => {
                    if c != 8 {
                        return None;
                    }
                    r -= 1;
                    c = 0;
                }
                '1'..='8' => c += ch as i32 - '0' as i32,
                _ if !ch.is_ascii() => return None,
                _ => {
                    let typ = FIGUR_ZEICHEN.iter().position(|&z| z == ch.to_ascii_lowercase() as u8).filter(|&p| p > 0)? as i8;
                    if !(0..8).contains(&c) || r < 0 {
                        return None;
                    }
                    f[(r * 8 + c) as usize] = if ch.is_ascii_uppercase() { typ } else { -typ };
                    c += 1;
                }
            }
            if c > 8 {
                return None;
            }
        }
        if r != 0 || c != 8 || f.iter().filter(|&&p| p == KOENIG).count() != 1 || f.iter().filter(|&&p| p == -KOENIG).count() != 1 {
            return None;
        }
        let weiss = t.next()? == "w";
        let mut rochade = 0;
        for ch in t.next().unwrap_or("-").chars() {
            rochade |= match ch {
                'K' => WK,
                'Q' => WD,
                'k' => SK,
                'q' => SD,
                _ => 0,
            };
        }
        // Rochaderechte nur mit König und Turm auf den Ausgangsfeldern
        for (recht, koenig, turm) in [(WK, 4, 7), (WD, 4, 0), (SK, 60, 63), (SD, 60, 56)] {
            let vz = if recht & (WK | WD) != 0 { 1 } else { -1 };
            if f[koenig] != KOENIG * vz || f[turm] != TURM * vz {
                rochade &= !recht;
            }
        }
        // e.p. nur hinter einem eben doppelt gezogenen Bauern auf leerem Feld
        let ep = t.next().and_then(feld_lesen).filter(|&e| {
            let (reihe, vor, bauer) = if weiss { (5, e as i32 - 8, -BAUER) } else { (2, e as i32 + 8, BAUER) };
            e / 8 == reihe && f[e as usize] == 0 && f[vor as usize] == bauer
        });
        let halbzuege = t.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let zug_nr = t.next().and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
        // keine Bauern auf Reihe 1 oder 8
        if (0..8).chain(56..64).any(|i| f[i].abs() == BAUER) {
            return None;
        }
        let s = Stellung { f, weiss, rochade, ep, halbzuege, zug_nr };
        // die Seite, die nicht am Zug ist, darf nicht im Schach stehen
        if s.angegriffen(s.koenig(!weiss), weiss) {
            return None;
        }
        Some(s)
    }

    pub fn fen(&self) -> String {
        let mut s = String::new();
        for r in (0..8).rev() {
            let mut leer = 0;
            for c in 0..8 {
                let p = self.f[r * 8 + c];
                if p == 0 {
                    leer += 1;
                    continue;
                }
                if leer > 0 {
                    s.push((b'0' + leer) as char);
                    leer = 0;
                }
                let z = FIGUR_ZEICHEN[p.unsigned_abs() as usize] as char;
                s.push(if p > 0 { z.to_ascii_uppercase() } else { z });
            }
            if leer > 0 {
                s.push((b'0' + leer) as char);
            }
            if r > 0 {
                s.push('/');
            }
        }
        s.push_str(if self.weiss { " w " } else { " b " });
        let mut r = String::new();
        for (b, z) in [(WK, 'K'), (WD, 'Q'), (SK, 'k'), (SD, 'q')] {
            if self.rochade & b != 0 {
                r.push(z);
            }
        }
        s.push_str(if r.is_empty() { "-" } else { &r });
        s.push(' ');
        s.push_str(&self.ep.map_or("-".to_string(), feld_name));
        s.push_str(&format!(" {} {}", self.halbzuege, self.zug_nr));
        s
    }

    /// Wird `s` von der Seite `weiss` angegriffen?
    pub fn angegriffen(&self, s: u8, weiss: bool) -> bool {
        let (r, c) = ((s / 8) as i32, (s % 8) as i32);
        let vz: i8 = if weiss { 1 } else { -1 };
        let at = |r: i32, c: i32| -> i8 { if (0..8).contains(&r) && (0..8).contains(&c) { self.f[(r * 8 + c) as usize] } else { 0 } };
        // Bauern greifen schräg nach vorn an
        let br = if weiss { r - 1 } else { r + 1 };
        if at(br, c - 1) == BAUER * vz || at(br, c + 1) == BAUER * vz {
            return true;
        }
        for (dr, dc) in [(1, 2), (2, 1), (-1, 2), (-2, 1), (1, -2), (2, -1), (-1, -2), (-2, -1)] {
            if at(r + dr, c + dc) == SPRINGER * vz {
                return true;
            }
        }
        for dr in -1..=1 {
            for dc in -1..=1 {
                if (dr, dc) != (0, 0) && at(r + dr, c + dc) == KOENIG * vz {
                    return true;
                }
            }
        }
        for (dr, dc, lang) in [(1, 0, TURM), (-1, 0, TURM), (0, 1, TURM), (0, -1, TURM), (1, 1, LAEUFER), (1, -1, LAEUFER), (-1, 1, LAEUFER), (-1, -1, LAEUFER)] {
            let (mut rr, mut cc) = (r + dr, c + dc);
            while (0..8).contains(&rr) && (0..8).contains(&cc) {
                let p = self.f[(rr * 8 + cc) as usize];
                if p != 0 {
                    if p == lang * vz || p == DAME * vz {
                        return true;
                    }
                    break;
                }
                rr += dr;
                cc += dc;
            }
        }
        false
    }

    pub fn koenig(&self, weiss: bool) -> u8 {
        let k = if weiss { KOENIG } else { -KOENIG };
        self.f.iter().position(|&p| p == k).unwrap_or(0) as u8
    }

    pub fn im_schach(&self) -> bool {
        self.angegriffen(self.koenig(self.weiss), !self.weiss)
    }

    /// Züge ohne Rücksicht auf das eigene Schach.
    fn pseudo(&self, nur_schlaege: bool) -> Vec<Zug> {
        let mut v = Vec::with_capacity(48);
        let vz: i8 = if self.weiss { 1 } else { -1 };
        let eigen = |p: i8| p * vz > 0;
        let feind = |p: i8| p * vz < 0;
        for s in 0..64u8 {
            let p = self.f[s as usize] * vz;
            if p <= 0 {
                continue;
            }
            let (r, c) = ((s / 8) as i32, (s % 8) as i32);
            let hin = |nach: i32, v: &mut Vec<Zug>| v.push(Zug { von: s, nach: nach as u8, umw: 0 });
            match p {
                BAUER => {
                    let vor = if self.weiss { 1 } else { -1 };
                    let r1 = r + vor;
                    let letzte = if self.weiss { 7 } else { 0 };
                    let start = if self.weiss { 1 } else { 6 };
                    let bauer = |nach: i32, v: &mut Vec<Zug>| {
                        if r1 == letzte {
                            for u in [DAME, SPRINGER, TURM, LAEUFER] {
                                v.push(Zug { von: s, nach: nach as u8, umw: u });
                            }
                        } else {
                            v.push(Zug { von: s, nach: nach as u8, umw: 0 });
                        }
                    };
                    if !(0..8).contains(&r1) {
                        continue;
                    }
                    if (!nur_schlaege || r1 == letzte) && self.f[(r1 * 8 + c) as usize] == 0 {
                        bauer(r1 * 8 + c, &mut v);
                        let r2 = r + 2 * vor;
                        if !nur_schlaege && r == start && self.f[(r2 * 8 + c) as usize] == 0 {
                            bauer(r2 * 8 + c, &mut v);
                        }
                    }
                    for dc in [-1, 1] {
                        let cc = c + dc;
                        if !(0..8).contains(&cc) {
                            continue;
                        }
                        let n = r1 * 8 + cc;
                        if feind(self.f[n as usize]) || self.ep == Some(n as u8) {
                            bauer(n, &mut v);
                        }
                    }
                }
                SPRINGER | KOENIG => {
                    let schritte: &[(i32, i32)] = if p == SPRINGER {
                        &[(1, 2), (2, 1), (-1, 2), (-2, 1), (1, -2), (2, -1), (-1, -2), (-2, -1)]
                    } else {
                        &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)]
                    };
                    for &(dr, dc) in schritte {
                        let (rr, cc) = (r + dr, c + dc);
                        if (0..8).contains(&rr) && (0..8).contains(&cc) {
                            let q = self.f[(rr * 8 + cc) as usize];
                            if feind(q) || (!nur_schlaege && q == 0) {
                                hin(rr * 8 + cc, &mut v);
                            }
                        }
                    }
                    if p == KOENIG && !nur_schlaege {
                        self.rochaden(s, &mut v);
                    }
                }
                _ => {
                    let richtungen: &[(i32, i32)] = match p {
                        LAEUFER => &[(1, 1), (1, -1), (-1, 1), (-1, -1)],
                        TURM => &[(1, 0), (-1, 0), (0, 1), (0, -1)],
                        _ => &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)],
                    };
                    for &(dr, dc) in richtungen {
                        let (mut rr, mut cc) = (r + dr, c + dc);
                        while (0..8).contains(&rr) && (0..8).contains(&cc) {
                            let q = self.f[(rr * 8 + cc) as usize];
                            if eigen(q) {
                                break;
                            }
                            if q != 0 || !nur_schlaege {
                                hin(rr * 8 + cc, &mut v);
                            }
                            if q != 0 {
                                break;
                            }
                            rr += dr;
                            cc += dc;
                        }
                    }
                }
            }
        }
        v
    }

    fn rochaden(&self, s: u8, v: &mut Vec<Zug>) {
        let (grund, kurz, lang) = if self.weiss { (0u8, WK, WD) } else { (56u8, SK, SD) };
        if s != grund + 4 || self.angegriffen(s, !self.weiss) {
            return;
        }
        let leer = |a: u8| self.f[a as usize] == 0;
        let sicher = |a: u8| !self.angegriffen(a, !self.weiss);
        let turm = if self.weiss { TURM } else { -TURM };
        if self.rochade & kurz != 0 && self.f[(grund + 7) as usize] == turm && leer(grund + 5) && leer(grund + 6) && sicher(grund + 5) && sicher(grund + 6) {
            v.push(Zug { von: s, nach: grund + 6, umw: 0 });
        }
        if self.rochade & lang != 0 && self.f[grund as usize] == turm && leer(grund + 1) && leer(grund + 2) && leer(grund + 3) && sicher(grund + 3) && sicher(grund + 2) {
            v.push(Zug { von: s, nach: grund + 2, umw: 0 });
        }
    }

    /// Zug ausführen (ohne Prüfung).
    pub fn ziehen(&self, z: Zug) -> Stellung {
        let mut n = *self;
        let p = n.f[z.von as usize];
        let geschlagen = n.f[z.nach as usize];
        let typ = p.abs();
        n.f[z.von as usize] = 0;
        n.f[z.nach as usize] = if z.umw != 0 { z.umw * p.signum() } else { p };
        if typ == BAUER && Some(z.nach) == self.ep {
            // en passant: geschlagener Bauer steht neben dem Ziel
            let opfer = if self.weiss { z.nach - 8 } else { z.nach + 8 };
            n.f[opfer as usize] = 0;
        }
        n.ep = None;
        if typ == BAUER && (i32::from(z.nach) - i32::from(z.von)).abs() == 16 {
            n.ep = Some((z.von + z.nach) / 2);
        }
        if typ == KOENIG && (i32::from(z.nach) - i32::from(z.von)).abs() == 2 {
            let (t_von, t_nach) = if z.nach > z.von { (z.von + 3, z.von + 1) } else { (z.von - 4, z.von - 1) };
            n.f[t_nach as usize] = n.f[t_von as usize];
            n.f[t_von as usize] = 0;
        }
        // Rochaderechte: König oder Turm gezogen bzw. geschlagen
        for (feld, recht) in [(4u8, WK | WD), (0, WD), (7, WK), (60, SK | SD), (56, SD), (63, SK)] {
            if z.von == feld || z.nach == feld {
                n.rochade &= !recht;
            }
        }
        n.halbzuege = if typ == BAUER || geschlagen != 0 { 0 } else { self.halbzuege.saturating_add(1) };
        if !self.weiss {
            n.zug_nr = n.zug_nr.saturating_add(1);
        }
        n.weiss = !self.weiss;
        n
    }

    /// Alle erlaubten Züge.
    pub fn zuege(&self) -> Vec<Zug> {
        self.pseudo(false)
            .into_iter()
            .filter(|&z| {
                let n = self.ziehen(z);
                !n.angegriffen(n.koenig(self.weiss), !self.weiss)
            })
            .collect()
    }

    fn schlaege(&self) -> Vec<Zug> {
        self.pseudo(true).into_iter().filter(|&z| {
            let n = self.ziehen(z);
            !n.angegriffen(n.koenig(self.weiss), !self.weiss)
        }).collect()
    }

    /// Kein Matt mehr möglich: nur Könige, König und eine Leichtfigur gegen
    /// König, oder nur Läufer (beliebig viele) alle auf Feldern einer Farbe.
    pub fn zu_wenig_material(&self) -> bool {
        let rest: Vec<(usize, i8)> = self.f.iter().enumerate().map(|(i, p)| (i, p.abs())).filter(|&(_, p)| p != 0 && p != KOENIG).collect();
        if rest.is_empty() || (rest.len() == 1 && (rest[0].1 == SPRINGER || rest[0].1 == LAEUFER)) {
            return true;
        }
        let farbe = |i: usize| (i / 8 + i % 8) % 2;
        rest.iter().all(|&(_, p)| p == LAEUFER) && rest.iter().all(|&(i, _)| farbe(i) == farbe(rest[0].0))
    }

    /// Kennwert für die Wiederholung (Figuren, am Zug, Rochade, e.p.).
    pub fn kennung(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        // e.p. zählt nur, wenn der Schlag wirklich möglich ist (FIDE)
        let ep = self.ep.filter(|&e| self.zuege().iter().any(|z| z.nach == e && self.f[z.von as usize].abs() == BAUER));
        for b in self.f.iter().map(|p| *p as u8).chain([u8::from(self.weiss), self.rochade, ep.unwrap_or(99)]) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h
    }
}

/// Anzahl der Blätter nach `tiefe` Halbzügen (Prüfung des Zuggenerators).
pub fn perft(s: &Stellung, tiefe: u32) -> u64 {
    if tiefe == 0 {
        return 1;
    }
    let z = s.zuege();
    if tiefe == 1 {
        return z.len() as u64;
    }
    z.iter().map(|&z| perft(&s.ziehen(z), tiefe - 1)).sum()
}

// --- Bewertung und Suche ---

const WERT: [i32; 7] = [0, 100, 320, 330, 500, 900, 0];

/// Lagewerte aus Sicht von Weiss, Zeile 0 = Reihe 8 (wie man das Brett liest).
#[rustfmt::skip]
const LAGE: [[i8; 64]; 6] = [
    // Bauer
    [ 0,  0,  0,  0,  0,  0,  0,  0,
     50, 50, 50, 50, 50, 50, 50, 50,
     10, 10, 20, 30, 30, 20, 10, 10,
      5,  5, 10, 25, 25, 10,  5,  5,
      0,  0,  0, 20, 20,  0,  0,  0,
      5, -5,-10,  0,  0,-10, -5,  5,
      5, 10, 10,-20,-20, 10, 10,  5,
      0,  0,  0,  0,  0,  0,  0,  0],
    // Springer
    [-50,-40,-30,-30,-30,-30,-40,-50,
     -40,-20,  0,  0,  0,  0,-20,-40,
     -30,  0, 10, 15, 15, 10,  0,-30,
     -30,  5, 15, 20, 20, 15,  5,-30,
     -30,  0, 15, 20, 20, 15,  0,-30,
     -30,  5, 10, 15, 15, 10,  5,-30,
     -40,-20,  0,  5,  5,  0,-20,-40,
     -50,-40,-30,-30,-30,-30,-40,-50],
    // Läufer
    [-20,-10,-10,-10,-10,-10,-10,-20,
     -10,  0,  0,  0,  0,  0,  0,-10,
     -10,  0,  5, 10, 10,  5,  0,-10,
     -10,  5,  5, 10, 10,  5,  5,-10,
     -10,  0, 10, 10, 10, 10,  0,-10,
     -10, 10, 10, 10, 10, 10, 10,-10,
     -10,  5,  0,  0,  0,  0,  5,-10,
     -20,-10,-10,-10,-10,-10,-10,-20],
    // Turm
    [ 0,  0,  0,  0,  0,  0,  0,  0,
      5, 10, 10, 10, 10, 10, 10,  5,
     -5,  0,  0,  0,  0,  0,  0, -5,
     -5,  0,  0,  0,  0,  0,  0, -5,
     -5,  0,  0,  0,  0,  0,  0, -5,
     -5,  0,  0,  0,  0,  0,  0, -5,
     -5,  0,  0,  0,  0,  0,  0, -5,
      0,  0,  0,  5,  5,  0,  0,  0],
    // Dame
    [-20,-10,-10, -5, -5,-10,-10,-20,
     -10,  0,  0,  0,  0,  0,  0,-10,
     -10,  0,  5,  5,  5,  5,  0,-10,
      -5,  0,  5,  5,  5,  5,  0, -5,
       0,  0,  5,  5,  5,  5,  0, -5,
     -10,  5,  5,  5,  5,  5,  0,-10,
     -10,  0,  5,  0,  0,  0,  0,-10,
     -20,-10,-10, -5, -5,-10,-10,-20],
    // König (Mittelspiel: hinten bleiben)
    [-30,-40,-40,-50,-50,-40,-40,-30,
     -30,-40,-40,-50,-50,-40,-40,-30,
     -30,-40,-40,-50,-50,-40,-40,-30,
     -30,-40,-40,-50,-50,-40,-40,-30,
     -20,-30,-30,-40,-40,-30,-30,-20,
     -10,-20,-20,-20,-20,-20,-20,-10,
      20, 20,  0,  0,  0,  0, 20, 20,
      20, 30, 10,  0,  0, 10, 30, 20],
];

/// Bewertung aus Sicht der Seite am Zug.
pub fn bewerten(s: &Stellung) -> i32 {
    let mut w = 0;
    for (i, &p) in s.f.iter().enumerate() {
        if p == 0 {
            continue;
        }
        let typ = p.unsigned_abs() as usize;
        let (r, c) = (i / 8, i % 8);
        // Tabelle: Zeile 0 = Reihe 8 aus Sicht des Besitzers
        let zeile = if p > 0 { 7 - r } else { r };
        let v = WERT[typ] + i32::from(LAGE[typ - 1][zeile * 8 + c]);
        w += if p > 0 { v } else { -v };
    }
    if s.weiss { w } else { -w }
}

fn ordnen(s: &Stellung, z: &mut [Zug]) {
    // MVV-LVA: wertvolles Opfer mit billigem Täter zuerst, dann Umwandlungen
    z.sort_by_key(|z| {
        let opfer = WERT[s.f[z.nach as usize].unsigned_abs() as usize];
        let taeter = WERT[s.f[z.von as usize].unsigned_abs() as usize];
        -(opfer * 10 - taeter / 10 + if z.umw != 0 { WERT[z.umw as usize] } else { 0 })
    });
}

/// Höchstens so viele Knoten je Tiefe (am Board einige Sekunden); wird es
/// mehr, gilt das Ergebnis der Tiefe davor.
const MAX_KNOTEN: u32 = 300_000;

fn ruhe(s: &Stellung, mut alpha: i32, beta: i32, abstand: i32, knoten: &mut u32) -> i32 {
    *knoten += 1;
    if *knoten > MAX_KNOTEN {
        return alpha;
    }
    // im Schach: alle Ausweichzüge (kein Stehenbleiben), ohne Zug ist es Matt
    // – sonst sieht die Suche am Horizont kein Matt (Review Z63)
    let mut z = if s.im_schach() {
        let z = s.zuege();
        if z.is_empty() {
            return (-MATT + abstand).max(alpha).min(beta);
        }
        z
    } else {
        let steht = bewerten(s);
        if steht >= beta {
            return beta;
        }
        alpha = alpha.max(steht);
        s.schlaege()
    };
    ordnen(s, &mut z);
    for zug in z {
        let w = -ruhe(&s.ziehen(zug), -beta, -alpha, abstand + 1, knoten);
        if w >= beta {
            return beta;
        }
        alpha = alpha.max(w);
    }
    alpha
}

fn suchen(s: &Stellung, tiefe: u32, mut alpha: i32, beta: i32, abstand: i32, knoten: &mut u32) -> i32 {
    if tiefe == 0 {
        return ruhe(s, alpha, beta, abstand, knoten);
    }
    *knoten += 1;
    if *knoten > MAX_KNOTEN {
        return alpha;
    }
    let mut z = s.zuege();
    if z.is_empty() {
        return if s.im_schach() { -MATT + abstand } else { 0 };
    }
    if s.halbzuege >= 100 || s.zu_wenig_material() {
        return 0;
    }
    ordnen(s, &mut z);
    for zug in z {
        let w = -suchen(&s.ziehen(zug), tiefe - 1, -beta, -alpha, abstand + 1, knoten);
        if w >= beta {
            return beta;
        }
        alpha = alpha.max(w);
    }
    alpha
}

/// Bester Zug für die Seite am Zug (feste Reihenfolge: gleiche Stellung →
/// gleicher Zug).
pub fn bester_zug(s: &Stellung, tiefe: u32) -> Option<Zug> {
    let mut z = s.zuege();
    ordnen(s, &mut z);
    let mut ergebnis = None;
    // Tiefe für Tiefe: reicht die Knotengrenze nicht, gilt die Tiefe davor
    for t in 1..=tiefe.max(1) {
        let mut knoten = 0;
        let mut bester = (i32::MIN, None);
        let mut alpha = -MATT - 1;
        let mut abgebrochen = false;
        for &zug in &z {
            let n = s.ziehen(zug);
            // Matt oder Patt gleich erkennen (auch auf Stufe „Leicht“)
            let w = if n.zuege().is_empty() {
                if n.im_schach() { MATT } else { 0 }
            } else {
                -suchen(&n, t - 1, -MATT - 1, -alpha, 1, &mut knoten)
            };
            // Knotengrenze mitten in diesem Zug: sein Wert taugt nichts
            if knoten > MAX_KNOTEN {
                abgebrochen = true;
                break;
            }
            if w > bester.0 {
                bester = (w, Some(zug));
                alpha = alpha.max(w);
            }
        }
        if abgebrochen {
            // Tiefe davor gilt; schon in Tiefe 1: bester fertig gesuchter
            // Zug, sonst der erste nach der Ordnung (Schläge zuerst)
            if ergebnis.is_none() {
                ergebnis = bester.1.or(z.first().copied());
            }
            break;
        }
        ergebnis = bester.1;
        // bester Zug zuerst: die nächste Tiefe schneidet früher
        if let Some(b) = ergebnis {
            if let Some(i) = z.iter().position(|&m| m == b) {
                z[..=i].rotate_right(1);
            }
        }
    }
    ergebnis
}

// --- Partie ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ende {
    Matt,
    Patt,
    Fuenfzig,
    Wiederholung,
    Material,
}

pub struct Partie {
    pub s: Stellung,
    /// Stellungen vor jedem Zug (für „Zurück“ und Wiederholungen).
    pub verlauf: Vec<(Stellung, Zug)>,
    pub ende: Option<Ende>,
}

impl Partie {
    pub fn neu(s: Stellung) -> Partie {
        let mut p = Partie { s, verlauf: Vec::new(), ende: None };
        p.ende = p.ende_pruefen();
        p
    }

    fn ende_pruefen(&self) -> Option<Ende> {
        if self.s.zuege().is_empty() {
            return Some(if self.s.im_schach() { Ende::Matt } else { Ende::Patt });
        }
        if self.s.halbzuege >= 100 {
            return Some(Ende::Fuenfzig);
        }
        if self.s.zu_wenig_material() {
            return Some(Ende::Material);
        }
        let k = self.s.kennung();
        if self.verlauf.iter().filter(|(v, _)| v.kennung() == k).count() >= 2 {
            return Some(Ende::Wiederholung);
        }
        None
    }

    pub fn ziehen(&mut self, z: Zug) -> bool {
        if self.ende.is_some() || !self.s.zuege().contains(&z) {
            return false;
        }
        self.verlauf.push((self.s, z));
        self.s = self.s.ziehen(z);
        self.ende = self.ende_pruefen();
        true
    }

    pub fn zurueck(&mut self) -> bool {
        match self.verlauf.pop() {
            Some((s, _)) => {
                self.s = s;
                self.ende = None;
                true
            }
            None => false,
        }
    }

    pub fn letzter(&self) -> Option<Zug> {
        self.verlauf.last().map(|(_, z)| *z)
    }

    /// Stellung zu Beginn der Partie.
    pub fn anfang(&self) -> Stellung {
        self.verlauf.first().map_or(self.s, |v| v.0)
    }

    /// Züge in Koordinatenschreibweise („e2e4 a7a8n“) zum Speichern.
    pub fn zuege_text(&self) -> String {
        let mut t = String::new();
        for (_, z) in &self.verlauf {
            if !t.is_empty() {
                t.push(' ');
            }
            t.push_str(&feld_name(z.von));
            t.push_str(&feld_name(z.nach));
            if z.umw != 0 {
                t.push(FIGUR_ZEICHEN[z.umw as usize] as char);
            }
        }
        t
    }

    /// Partie aus Anfangsstellung und Zügen nachspielen; `None` bei einem
    /// unerlaubten Zug.
    pub fn nachspielen(anfang: Stellung, zuege: &str) -> Option<Partie> {
        let mut p = Partie::neu(anfang);
        for w in zuege.split_whitespace() {
            let von = feld_lesen(w.get(0..2)?)?;
            let nach = feld_lesen(w.get(2..4)?)?;
            let umw = match w.get(4..) {
                Some("") | None => 0,
                Some(u) => FIGUR_ZEICHEN.iter().position(|&c| u.as_bytes() == [c]).filter(|&i| (2..=5).contains(&i))? as i8,
            };
            if !p.ziehen(Zug { von, nach, umw }) {
                return None;
            }
        }
        Some(p)
    }
}

/// Zug in kurzer Schreibweise („e2-e4“, „Sg1xf3“, „O-O“, „e7-e8D“).
pub fn zug_text(s: &Stellung, z: Zug) -> String {
    let p = s.f[z.von as usize].abs();
    if p == KOENIG && (i32::from(z.nach) - i32::from(z.von)).abs() == 2 {
        return if z.nach > z.von { "O-O".into() } else { "O-O-O".into() };
    }
    let buchstabe = |t: i8| -> &str {
        match t {
            SPRINGER => t_kurz("N", "S"),
            LAEUFER => t_kurz("B", "L"),
            TURM => t_kurz("R", "T"),
            DAME => t_kurz("Q", "D"),
            KOENIG => t_kurz("K", "K"),
            _ => "",
        }
    };
    let schlag = s.f[z.nach as usize] != 0 || (p == BAUER && Some(z.nach) == s.ep);
    let mut t = format!("{}{}{}{}", buchstabe(p), feld_name(z.von), if schlag { "x" } else { "-" }, feld_name(z.nach));
    if z.umw != 0 {
        t.push_str(buchstabe(z.umw));
    }
    let n = s.ziehen(z);
    if n.im_schach() {
        t.push(if n.zuege().is_empty() { '#' } else { '+' });
    }
    t
}

fn t_kurz(en: &'static str, de: &'static str) -> &'static str {
    t(en, de)
}

// --- Oberfläche ---

/// Figuren 12 × 12, doppelt gross gezeichnet, mit Rand.
#[rustfmt::skip]
const BILDER: [[&str; 12]; 6] = [
    ["............", "............", ".....##.....", "....####....", "....####....", ".....##.....", "....####....", ".....##.....", "....####....", "...######...", "..########..", "............"],
    ["............", "....##......", "...#####....", "..###.###...", "..########..", "...#..####..", ".....####...", "....#####...", "....#####...", "...#######..", "..#########.", "............"],
    ["............", ".....##.....", "....##.#....", "....#.##....", "....####....", ".....##.....", "....####....", ".....##.....", "....####....", "...######...", "..########..", "............"],
    ["............", "..##.##.##..", "..########..", "...######...", "...######...", "...######...", "...######...", "...######...", "..########..", "..########..", ".##########.", "............"],
    ["............", ".#..#..#..#.", ".#.##.##.##.", "..########..", "..########..", "...######...", "....####....", "....####....", "...######...", "..########..", ".##########.", "............"],
    [".....##.....", "....####....", ".....##.....", "..##.##.##..", ".###.##.###.", ".##########.", "..########..", "...######...", "....####....", "...######...", "..########..", "............"],
];

const HELL: u32 = 0xF0D9B5;
const DUNKEL: u32 = 0xB58863;
const WAHL: u32 = 0x8CC56B;
const LETZTER: u32 = 0xD8C85A;
const SCHACH: u32 = 0xE35D5D;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lage {
    DuDran,
    ComputerDran,
    Vorbei,
}

struct Zustand {
    p: Partie,
    stufe: usize,
    /// Du spielst Weiss.
    du_weiss: bool,
    wahl: Option<u8>,
    meldung: Option<String>,
}

impl Zustand {
    fn lage(&self) -> Lage {
        if self.p.ende.is_some() {
            Lage::Vorbei
        } else if self.p.s.weiss == self.du_weiss {
            Lage::DuDran
        } else {
            Lage::ComputerDran
        }
    }
}

const TIEFE: [u32; 3] = [1, 2, 3];

fn stufe_name(stufe: usize) -> &'static str {
    match stufe {
        0 => t("Easy", "Leicht"),
        1 => t("Medium", "Mittel"),
        _ => t("Hard", "Schwer"),
    }
}

static ZULETZT: crate::Textmerker = crate::Textmerker::neu();

/// Für Tests: „Zug <n>, <Lage>, <Ende>, <letzter Zug>“.
pub fn zuletzt() -> String {
    ZULETZT.holen()
}

/// Bildschirmlage (Arbeitsbereich) eines Felds; das Brett dreht sich, wenn
/// du Schwarz spielst.
fn feld_lage(s: u8, du_weiss: bool) -> (i32, i32) {
    let (r, c) = ((s / 8) as i32, (s % 8) as i32);
    let (zeile, spalte) = if du_weiss { (7 - r, c) } else { (r, 7 - c) };
    (BX + spalte * ZELLE, BY + zeile * ZELLE)
}

/// Mitte eines Felds im Arbeitsbereich (für Tests), z. B. „e2“.
pub fn feld_mitte(name: &str, du_weiss: bool) -> (i32, i32) {
    let (x, y) = feld_lage(feld_lesen(name).expect("Feld"), du_weiss);
    (x + ZELLE / 2, y + ZELLE / 2)
}

fn feld_bei(x: i32, y: i32, du_weiss: bool) -> Option<u8> {
    let (spalte, zeile) = ((x - BX).div_euclid(ZELLE), (y - BY).div_euclid(ZELLE));
    if !(0..8).contains(&spalte) || !(0..8).contains(&zeile) {
        return None;
    }
    let (r, c) = if du_weiss { (7 - zeile, spalte) } else { (zeile, 7 - spalte) };
    Some((r * 8 + c) as u8)
}

pub fn knopf_lage(id: u32) -> (i32, i32, i32, i32) {
    let i = (id - K_NEU) as i32;
    let w = (SW - 6) / 2;
    (SX + (i % 2) * (w + 6), KNOPF_Y + (i / 2) * (KH + 6), w, KH)
}

pub fn knopf_mitte(id: u32) -> (i32, i32) {
    let (x, y, w, h) = knopf_lage(id);
    (x + w / 2, y + h / 2)
}

fn text(x: i32, y: i32, s: &str, farbe: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn rechteck(x: i32, y: i32, w: i32, h: i32, farbe: u32) {
    sys::rechteck((x as u32) << 16 | w as u32, (y as u32) << 16 | h as u32, farbe);
}

/// Ein Feld als Bild (BGR) mit Grund, Markierungen und Figur – ein Aufruf
/// pro Feld statt vieler Rechtecke.
fn feld_bild(grund: u32, figur: i8, punkt: Option<bool>) -> Vec<u8> {
    let n = ZELLE as usize;
    let mut px = vec![grund; n * n];
    if let Some(schlag) = punkt {
        // Zielfeld: Punkt (leer) bzw. Ring (Schlag)
        let m = n as i32 / 2;
        for y in 0..n as i32 {
            for x in 0..n as i32 {
                let d = (x - m) * (x - m) + (y - m) * (y - m);
                let an = if schlag { (11 * 11..=13 * 13).contains(&d) } else { d <= 4 * 4 };
                if an {
                    px[(y * n as i32 + x) as usize] = 0x5A7D45;
                }
            }
        }
    }
    if figur != 0 {
        let bild = &BILDER[figur.unsigned_abs() as usize - 1];
        let an = |x: i32, y: i32| (0..12).contains(&x) && (0..12).contains(&y) && bild[y as usize].as_bytes()[x as usize] == b'#';
        let (fuell, rand) = if figur > 0 { (0xFAF7EE, 0x1C1C1C) } else { (0x2B2B30, 0x0A0A0A) };
        let o = (n as i32 - 24) / 2;
        for y in -1..13 {
            for x in -1..13 {
                let farbe = if an(x, y) {
                    fuell
                } else if an(x - 1, y) || an(x + 1, y) || an(x, y - 1) || an(x, y + 1) {
                    rand
                } else {
                    continue;
                };
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (px_x, px_y) = (o + 2 * x + dx, o + 2 * y + dy);
                    if (0..n as i32).contains(&px_x) && (0..n as i32).contains(&px_y) {
                        px[(px_y * n as i32 + px_x) as usize] = farbe;
                    }
                }
            }
        }
        // Lichtkante auf schwarzen Figuren, damit sie auf dunklem Feld lesbar bleiben
        if figur < 0 {
            for y in 0..12 {
                for x in 0..12 {
                    if an(x, y) && !an(x, y - 1) {
                        let (px_x, px_y) = (o + 2 * x, o + 2 * y);
                        for dx in 0..2 {
                            px[(px_y * n as i32 + px_x + dx) as usize] = 0x707078;
                        }
                    }
                }
            }
        }
    }
    px.iter().flat_map(|&c| [c as u8, (c >> 8) as u8, (c >> 16) as u8]).collect()
}

fn brett_zeichnen(z: &Zustand) {
    let ziele: Vec<Zug> = z.wahl.map(|w| z.p.s.zuege().into_iter().filter(|m| m.von == w).collect()).unwrap_or_default();
    let letzter = z.p.letzter();
    let schach = z.p.s.im_schach().then(|| z.p.s.koenig(z.p.s.weiss));
    for s in 0..64u8 {
        let (x, y) = feld_lage(s, z.du_weiss);
        let hell = (s / 8 + s % 8) % 2 == 1;
        let mut grund = if hell { HELL } else { DUNKEL };
        if letzter.is_some_and(|l| l.von == s || l.nach == s) {
            grund = LETZTER;
        }
        if z.wahl == Some(s) {
            grund = WAHL;
        }
        if schach == Some(s) {
            grund = SCHACH;
        }
        let punkt = ziele.iter().find(|m| m.nach == s).map(|_| z.p.s.f[s as usize] != 0);
        sys::bild(&feld_bild(grund, z.p.s.f[s as usize], punkt), (ZELLE as u32) << 16 | ZELLE as u32, (x as u32) << 16 | y as u32);
    }
    for i in 0..8 {
        let reihe = if z.du_weiss { 8 - i } else { i + 1 };
        text(BX - 14, BY + i * ZELLE + 6, &reihe.to_string(), 0x505860);
        let linie = if z.du_weiss { b'a' + i as u8 } else { b'h' - i as u8 };
        text(BX + i * ZELLE + 10, BY + 8 * ZELLE + 2, &(linie as char).to_string(), 0x505860);
    }
}

fn leiste_zeichnen(z: &Zustand) {
    rechteck(SX, BY, SW, KNOPF_Y - BY - 6, 0xE8EAEE);
    let lage = z.lage();
    let farbe = if z.du_weiss { t("White", "Weiss") } else { t("Black", "Schwarz") };
    text(SX + 8, BY + 6, &format!("{} {farbe}  -  {}", t("You:", "Du:"), stufe_name(z.stufe)), 0x10202F);
    let (s, f) = match (lage, z.p.ende) {
        (Lage::Vorbei, Some(Ende::Matt)) if z.p.s.weiss != z.du_weiss => (t("Checkmate - you won!", "Schachmatt - du hast gewonnen!"), 0x2E9E6F),
        (Lage::Vorbei, Some(Ende::Matt)) => (t("Checkmate - the computer won.", "Schachmatt - der Computer gewinnt."), 0xC62828),
        (Lage::Vorbei, Some(Ende::Patt)) => (t("Stalemate - draw.", "Patt - unentschieden."), 0x34414E),
        (Lage::Vorbei, Some(Ende::Fuenfzig)) => (t("Draw (50-move rule).", "Remis (50-Züge-Regel)."), 0x34414E),
        (Lage::Vorbei, Some(Ende::Wiederholung)) => (t("Draw (repetition).", "Remis (Wiederholung)."), 0x34414E),
        (Lage::Vorbei, _) => (t("Draw (not enough material).", "Remis (zu wenig Material)."), 0x34414E),
        (Lage::ComputerDran, _) => (t("Computer is thinking ...", "Computer denkt nach ..."), 0x34414E),
        (Lage::DuDran, _) if z.p.s.im_schach() => (t("Check! Your move.", "Schach! Du bist dran."), 0xC62828),
        (Lage::DuDran, _) => (t("Your move: tap a piece.", "Du bist dran: Figur antippen."), 0x34414E),
    };
    text(SX + 8, BY + 30, s, f);
    // letzte Züge
    let n = z.p.verlauf.len();
    let mut y = BY + 56;
    for (i, (st, zug)) in z.p.verlauf.iter().enumerate().skip(n.saturating_sub(3)) {
        let nr = st.zug_nr;
        let wer = if st.weiss { format!("{nr}.") } else { format!("{nr}...") };
        text(SX + 8, y, &format!("{wer} {}", zug_text(st, *zug)), if i + 1 == n { 0x10202F } else { 0x707A88 });
        y += 20;
    }
    if let Some(m) = &z.meldung {
        text(SX + 8, KNOPF_Y - 26, m, 0xC62828);
    }
    ZULETZT.setzen(&format!(
        "Zug {}, {:?}, {:?}, {}",
        n,
        lage,
        z.p.ende,
        z.p.verlauf.last().map(|(st, zug)| zug_text(st, *zug)).unwrap_or_default()
    ));
}

fn knoepfe_zeichnen(z: &Zustand) {
    let stufe = format!("{}: {}", t("Level", "Stufe"), stufe_name(z.stufe));
    let farbe = if z.du_weiss { t("Play black", "Schwarz spielen") } else { t("Play white", "Weiss spielen") };
    for (id, name, blau) in [(K_NEU, t("New game", "Neues Spiel"), true), (K_STUFE, stufe.as_str(), false), (K_FARBE, farbe, false), (K_ZURUECK, t("Take back", "Zurück"), false)] {
        let (x, y, w, h) = knopf_lage(id);
        crate::shell::knopf_mit_text(id, x, y, w, h, if blau { 0x3A7BD5 } else { 0xD8DDE4 }, name, if blau { 0xFFFFFF } else { 0x202020 });
    }
}

fn zeichnen(z: &Zustand) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xE8EAEE, 0, Some(t("Chess", "Schach")));
    knoepfe_zeichnen(z);
    brett_zeichnen(z);
    leiste_zeichnen(z);
    sys::neuzeichnen(2);
}

/// Board-Testbuild: weder laden noch speichern (die Einstellungen am Board
/// bleiben unberührt).
pub static OHNE_SPEICHERN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn speichern(z: &Zustand) {
    if OHNE_SPEICHERN.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    // Stufe;Farbe;aktuelle Stellung;Anfangsstellung;Züge (Verlauf bleibt
    // für „Zurück“ und Wiederholungen auch nach einem Neustart)
    crate::konfig::schach_setzen(&format!("{};{};{};{};{}", z.stufe, if z.du_weiss { "w" } else { "b" }, z.p.s.fen(), z.p.anfang().fen(), z.p.zuege_text()));
}

fn laden() -> Zustand {
    let mut z = Zustand { p: Partie::neu(Stellung::start()), stufe: 1, du_weiss: true, wahl: None, meldung: None };
    if let Some(s) = crate::konfig::schach().filter(|_| !OHNE_SPEICHERN.load(std::sync::atomic::Ordering::Relaxed)) {
        let mut t = s.splitn(5, ';');
        if let (Some(st), Some(fa), Some(fen)) = (t.next(), t.next(), t.next()) {
            if let (Ok(st), Some(pos)) = (st.parse::<usize>(), Stellung::aus_fen(fen)) {
                z.stufe = st.min(2);
                z.du_weiss = fa != "b";
                // mit Verlauf, wenn er genau zur gespeicherten Stellung führt
                let mit_verlauf = t
                    .next()
                    .and_then(Stellung::aus_fen)
                    .and_then(|a| Partie::nachspielen(a, t.next().unwrap_or("")))
                    .filter(|p| p.s.fen() == pos.fen());
                z.p = mit_verlauf.unwrap_or_else(|| Partie::neu(pos));
            }
        }
    }
    z
}

/// Umwandlung: Figur wählen (Menü an der Stelle des Felds).
fn umwandlung_waehlen(z: &Zustand, nach: u8) -> Option<i8> {
    let (x, y) = feld_lage(nach, z.du_weiss);
    let skin = kern::kern_abschnitt(|| kern::fenster::mit_welt(|w| w.skin.hoehe));
    let (sx, sy) = (FX + 5 + x + ZELLE / 2, FY + skin + y + ZELLE / 2);
    let wahl = kolibri::dialog::kontextmenue(sx, sy, &[t("Queen", "Dame"), t("Rook", "Turm"), t("Bishop", "Läufer"), t("Knight", "Springer")])?;
    Some([DAME, TURM, LAEUFER, SPRINGER][wahl])
}

/// Feld angetippt; true = ein Zug wurde gemacht.
fn tippen(z: &mut Zustand, feld: u8) -> bool {
    if z.lage() != Lage::DuDran {
        return false;
    }
    let p = z.p.s.f[feld as usize];
    let eigen = p != 0 && (p > 0) == z.du_weiss;
    if let Some(von) = z.wahl {
        let passend: Vec<Zug> = z.p.s.zuege().into_iter().filter(|m| m.von == von && m.nach == feld).collect();
        if let Some(&erster) = passend.first() {
            let zug = if erster.umw != 0 {
                match umwandlung_waehlen(z, feld) {
                    Some(u) => Zug { umw: u, ..erster },
                    None => {
                        z.wahl = None;
                        return false;
                    }
                }
            } else {
                erster
            };
            z.wahl = None;
            return z.p.ziehen(zug);
        }
    }
    z.wahl = if eigen && z.wahl != Some(feld) && z.p.s.zuege().iter().any(|m| m.von == feld) { Some(feld) } else { None };
    false
}

/// Programm „schach“.
pub fn programm() {
    let mut z = laden();
    sys::maske(0xC000_0027);
    zeichnen(&z);
    loop {
        let warten = if z.lage() == Lage::ComputerDran { 10 } else { 100 };
        let mut gezogen = false;
        match sys::warte_ereignis_max(warten) {
            0 if z.lage() == Lage::ComputerDran => {
                let t0 = sys::zeitzaehler();
                if let Some(zug) = bester_zug(&z.p.s, TIEFE[z.stufe]) {
                    sys::debug_text(&format!("Schach: Computer {} ({} ms)", zug_text(&z.p.s, zug), (sys::zeitzaehler() - t0) * 10));
                    gezogen = z.p.ziehen(zug);
                }
            }
            1 => zeichnen(&z),
            2 => while sys::taste() & 0xFF != 1 {},
            3 => {
                z.meldung = None;
                match sys::knopf_id() >> 8 {
                    1 => return,
                    K_NEU => {
                        z.p = Partie::neu(Stellung::start());
                        z.wahl = None;
                        gezogen = true;
                    }
                    K_STUFE => {
                        z.stufe = (z.stufe + 1) % 3;
                        gezogen = true;
                    }
                    K_FARBE => {
                        // Seite wechseln: neue Partie, der Computer beginnt mit Weiss
                        z.du_weiss = !z.du_weiss;
                        z.p = Partie::neu(Stellung::start());
                        z.wahl = None;
                        gezogen = true;
                    }
                    K_ZURUECK => {
                        // eigenen Zug samt Antwort zurücknehmen
                        // nur, wenn es einen eigenen Zug gibt (sonst spielte der
                        // Computer seinen ersten Zug gleich wieder)
                        let eigener = z.p.verlauf.iter().any(|(s, _)| s.weiss == z.du_weiss);
                        if eigener {
                            while z.p.zurueck() {
                                if z.p.s.weiss == z.du_weiss {
                                    break;
                                }
                            }
                        } else {
                            z.meldung = Some(t("Nothing to take back", "Nichts zurückzunehmen").into());
                        }
                        z.wahl = None;
                        gezogen = true;
                    }
                    _ => {}
                }
                if gezogen {
                    zeichnen(&z);
                }
            }
            6 => {
                let m = sys::maus(3);
                if m & 3 << 8 != 0 {
                    if let Some(f) = sys::druck_lage_holen().and_then(|(px, py)| feld_bei(px, py, z.du_weiss)) {
                        z.meldung = None;
                        gezogen = tippen(&mut z, f);
                        brett_zeichnen(&z);
                        leiste_zeichnen(&z);
                    }
                }
            }
            _ => {}
        }
        if gezogen {
            speichern(&z);
            brett_zeichnen(&z);
            leiste_zeichnen(&z);
            sys::debug_text(&format!("Schach: {}", zuletzt()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fen_hin_und_zurueck() {
        let s = Stellung::start();
        assert_eq!(s.fen(), START);
        let k = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
        assert_eq!(Stellung::aus_fen(k).unwrap().fen(), k);
        assert!(Stellung::aus_fen("8/8/8 w - - 0 1").is_none());
        assert!(Stellung::aus_fen("rnbqkbnr/pppppppp/9/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").is_none());
        assert!(Stellung::aus_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_none(), "ohne Könige");
    }

    /// Bekannte Perft-Zahlen (chessprogramming.org/Perft_Results).
    #[test]
    fn perft_zahlen() {
        let s = Stellung::start();
        assert_eq!([1, 2, 3, 4].map(|t| perft(&s, t)), [20, 400, 8_902, 197_281]);
        let kiwi = Stellung::aus_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        assert_eq!([1, 2, 3].map(|t| perft(&kiwi, t)), [48, 2_039, 97_862]);
        let p3 = Stellung::aus_fen("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1").unwrap();
        assert_eq!([1, 2, 3, 4].map(|t| perft(&p3, t)), [14, 191, 2_812, 43_238]);
        let p5 = Stellung::aus_fen("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8").unwrap();
        assert_eq!([1, 2, 3].map(|t| perft(&p5, t)), [44, 1_486, 62_379]);
    }

    #[test]
    fn matt_patt_remis() {
        // Schäfermatt: Dh5xf7#
        let s = Stellung::aus_fen("r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 2 4").unwrap();
        let mut p = Partie::neu(s);
        let zug = Zug { von: feld_lesen("h5").unwrap(), nach: feld_lesen("f7").unwrap(), umw: 0 };
        assert_eq!(zug_text(&p.s, zug), "Qh5xf7#");
        // der Computer findet das Matt auf jeder Stufe
        for t in TIEFE {
            assert_eq!(bester_zug(&p.s, t), Some(zug), "Tiefe {t}");
        }
        assert!(p.ziehen(zug));
        assert_eq!(p.ende, Some(Ende::Matt));
        assert!(!p.ziehen(Zug { von: 52, nach: 44, umw: 0 }), "nach dem Ende kein Zug");
        // Patt
        let patt = Partie::neu(Stellung::aus_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap());
        assert_eq!(patt.ende, Some(Ende::Patt));
        assert_eq!(Partie::neu(Stellung::aus_fen("8/8/4k3/8/8/3NK3/8/8 w - - 0 1").unwrap()).ende, Some(Ende::Material));
        assert_eq!(Partie::neu(Stellung::aus_fen("8/8/4k3/8/8/3RK3/8/8 w - - 100 80").unwrap()).ende, Some(Ende::Fuenfzig));
        // Wiederholung: Springer hin und her
        let mut w = Partie::neu(Stellung::start());
        let zuege = ["g1f3", "g8f6", "f3g1", "f6g8"];
        'aussen: for _ in 0..3 {
            for z in zuege {
                let zug = Zug { von: feld_lesen(&z[..2]).unwrap(), nach: feld_lesen(&z[2..]).unwrap(), umw: 0 };
                assert!(w.ziehen(zug), "{z}");
                if w.ende.is_some() {
                    break 'aussen;
                }
            }
        }
        assert_eq!(w.ende, Some(Ende::Wiederholung));
        assert_eq!(w.verlauf.len(), 8);
    }

    fn zug(z: &str) -> Zug {
        Zug { von: feld_lesen(&z[..2]).unwrap(), nach: feld_lesen(&z[2..4]).unwrap(), umw: 0 }
    }

    /// Review Z63: Matt am Horizont, FEN-Prüfung, e.p. in der Wiederholung,
    /// gleichfarbige Läufer, Speichern mit Verlauf.
    #[test]
    fn regeln_aus_dem_review() {
        // …Txa4 verliert durch Te8#: Stufe Mittel (Tiefe 2) sieht das jetzt
        let s = Stellung::aus_fen("r5k1/5ppp/8/8/Q7/8/5PPP/4R1K1 b - - 0 1").unwrap();
        for t in [2, 3] {
            assert_ne!(bester_zug(&s, t), Some(zug("a8a4")), "Tiefe {t}");
        }
        // kaputte Stellungen werden abgelehnt
        assert!(Stellung::aus_fen("4k3/8/8/8/8/8/8/4R1K1 w - - 0 1").is_none(), "Schwarz im Schach, Weiss am Zug");
        assert!(Stellung::aus_fen("4k2P/8/8/8/8/8/8/4K3 w - - 0 1").is_none(), "Bauer auf Reihe 8");
        assert!(Stellung::aus_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1\u{170}").is_some());
        assert!(Stellung::aus_fen("4k3/8/8/8/8/8/8/4\u{170}K2 w - - 0 1").is_none(), "kein ASCII");
        // e.p.-Feld ohne passenden Bauern fällt weg, Rochade ohne Turm auch
        let s = Stellung::aus_fen("4k3/8/8/8/8/8/8/4K3 w Kq e6 0 1").unwrap();
        assert_eq!((s.ep, s.rochade), (None, 0));
        assert_eq!(Stellung::aus_fen("4k3/8/8/4p3/8/8/8/4K3 w - e6 0 1").unwrap().ep, Some(feld_lesen("e6").unwrap()));
        // Wiederholung: Stellung nach 1.e4 zählt auch ohne möglichen e.p.-Schlag
        let mut w = Partie::neu(Stellung::start());
        for z in ["e2e4", "b8c6", "g1f3", "c6b8", "f3g1", "b8c6", "g1f3", "c6b8", "f3g1"] {
            assert!(w.ziehen(zug(z)), "{z}");
        }
        assert_eq!(w.ende, Some(Ende::Wiederholung));
        // gleichfarbige Läufer: Remis, verschiedenfarbige nicht
        assert!(Stellung::aus_fen("4k3/8/8/2b5/8/8/3B4/4K3 w - - 0 1").unwrap().zu_wenig_material());
        assert!(!Stellung::aus_fen("4k3/8/8/2b5/8/8/2B5/4K3 w - - 0 1").unwrap().zu_wenig_material());
        // Speichern mit Verlauf: nachspielen, auch Umwandlung
        let mut p = Partie::neu(Stellung::aus_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").unwrap());
        assert!(p.ziehen(Zug { umw: DAME, ..zug("a7a8") }));
        assert!(p.ziehen(zug("e8d7")));
        assert_eq!(p.zuege_text(), "a7a8q e8d7");
        let q = Partie::nachspielen(p.anfang(), &p.zuege_text()).unwrap();
        assert_eq!((q.s.fen(), q.verlauf.len()), (p.s.fen(), 2));
        assert!(Partie::nachspielen(p.anfang(), "a7a8x").is_none());
        assert!(Partie::nachspielen(p.anfang(), "e1e3").is_none());
        assert!(Partie::nachspielen(p.anfang(), "ä").is_none());
    }

    #[test]
    fn sonderzuege() {
        // en passant
        let s = Stellung::aus_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").unwrap();
        let ep = Zug { von: feld_lesen("e5").unwrap(), nach: feld_lesen("d6").unwrap(), umw: 0 };
        assert!(s.zuege().contains(&ep));
        let n = s.ziehen(ep);
        assert_eq!(n.f[feld_lesen("d5").unwrap() as usize], 0, "Bauer geschlagen");
        assert_eq!(zug_text(&s, ep), "e5xd6");
        // Rochade, nicht durch angegriffene Felder
        let r = Stellung::aus_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        let oo = Zug { von: 4, nach: 6, umw: 0 };
        assert!(r.zuege().contains(&oo));
        let n = r.ziehen(oo);
        assert_eq!((n.f[5], n.f[7], n.rochade & (WK | WD)), (TURM, 0, 0));
        assert_eq!(zug_text(&r, oo), "O-O");
        let r2 = Stellung::aus_fen("r3k2r/8/8/8/8/8/5r2/R3K2R w KQkq - 0 1").unwrap();
        assert!(!r2.zuege().contains(&oo), "f1 angegriffen");
        // Umwandlung in alle vier Figuren
        let u = Stellung::aus_fen("8/P3k3/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let umw: Vec<i8> = u.zuege().iter().filter(|z| z.von == 48).map(|z| z.umw).collect();
        assert_eq!(umw, vec![DAME, SPRINGER, TURM, LAEUFER]);
        assert_eq!(u.ziehen(Zug { von: 48, nach: 56, umw: SPRINGER }).f[56], SPRINGER);
        // Bewertung: Mehrfigur zählt
        assert!(bewerten(&Stellung::aus_fen("4k3/8/8/8/8/8/8/3QK3 w - - 0 1").unwrap()) > 800);
        assert!(bewerten(&Stellung::aus_fen("4k3/8/8/8/8/8/8/3QK3 b - - 0 1").unwrap()) < -800);
    }

    #[test]
    fn computer_schlaegt_haengende_dame() {
        // schwarze Dame auf d5 ungedeckt, weisser Springer kann schlagen
        let s = Stellung::aus_fen("4k3/8/8/3q4/8/4N3/8/4K3 w - - 0 1").unwrap();
        let schlag = Zug { von: feld_lesen("e3").unwrap(), nach: feld_lesen("d5").unwrap(), umw: 0 };
        for t in TIEFE {
            assert_eq!(bester_zug(&s, t), Some(schlag), "Tiefe {t}");
        }
    }
}

