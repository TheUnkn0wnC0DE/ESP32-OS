//! CCITT-Fax (Y4, `CCITTFaxDecode`): Gruppe 3 eindimensional (K = 0),
//! zweidimensional (K > 0) und Gruppe 4 (K < 0), wie ITU-T T.4/T.6.
//! Ergebnis: Zeilen mit 1 Bit je Bildpunkt, Weiss = 1 (bei `BlackIs1`
//! Schwarz = 1), wie es PDF für DeviceGray mit 1 Bit erwartet.

use std::sync::OnceLock;

/// Parameter aus `/DecodeParms`
pub struct Parameter {
    pub k: i32,
    pub spalten: usize,
    pub zeilen: usize,
    pub byte_ausgerichtet: bool,
    pub schwarz_ist_1: bool,
}

// Codes (Bits als Text) → Lauflänge; weiss und schwarz, Abschluss- und
// Aufbaucodes; die erweiterten Aufbaucodes gelten für beide Farben.
const WEISS: &str = "00110101 0 000111 1 0111 2 1000 3 1011 4 1100 5 1110 6 1111 7 10011 8 10100 9 00111 10 01000 11 001000 12 000011 13 \
110100 14 110101 15 101010 16 101011 17 0100111 18 0001100 19 0001000 20 0010111 21 0000011 22 0000100 23 0101000 24 0101011 25 0010011 26 \
0100100 27 0011000 28 00000010 29 00000011 30 00011010 31 00011011 32 00010010 33 00010011 34 00010100 35 00010101 36 00010110 37 00010111 38 \
00101000 39 00101001 40 00101010 41 00101011 42 00101100 43 00101101 44 00000100 45 00000101 46 00001010 47 00001011 48 01010010 49 01010011 50 \
01010100 51 01010101 52 00100100 53 00100101 54 01011000 55 01011001 56 01011010 57 01011011 58 01001010 59 01001011 60 00110010 61 00110011 62 \
00110100 63 11011 64 10010 128 010111 192 0110111 256 00110110 320 00110111 384 01100100 448 01100101 512 01101000 576 01100111 640 011001100 704 \
011001101 768 011010010 832 011010011 896 011010100 960 011010101 1024 011010110 1088 011010111 1152 011011000 1216 011011001 1280 011011010 1344 \
011011011 1408 010011000 1472 010011001 1536 010011010 1600 011000 1664 010011011 1728";

const SCHWARZ: &str = "0000110111 0 010 1 11 2 10 3 011 4 0011 5 0010 6 00011 7 000101 8 000100 9 0000100 10 0000101 11 0000111 12 00000100 13 \
00000111 14 000011000 15 0000010111 16 0000011000 17 0000001000 18 00001100111 19 00001101000 20 00001101100 21 00000110111 22 00000101000 23 \
00000010111 24 00000011000 25 000011001010 26 000011001011 27 000011001100 28 000011001101 29 000001101000 30 000001101001 31 000001101010 32 \
000001101011 33 000011010010 34 000011010011 35 000011010100 36 000011010101 37 000011010110 38 000011010111 39 000001101100 40 000001101101 41 \
000011011010 42 000011011011 43 000001010100 44 000001010101 45 000001010110 46 000001010111 47 000001100100 48 000001100101 49 000001010010 50 \
000001010011 51 000000100100 52 000000110111 53 000000111000 54 000000100111 55 000000101000 56 000001011000 57 000001011001 58 000000101011 59 \
000000101100 60 000001011010 61 000001100110 62 000001100111 63 0000001111 64 000011001000 128 000011001001 192 000001011011 256 000000110011 320 \
000000110100 384 000000110101 448 0000001101100 512 0000001101101 576 0000001001010 640 0000001001011 704 0000001001100 768 0000001001101 832 \
0000001110010 896 0000001110011 960 0000001110100 1024 0000001110101 1088 0000001110110 1152 0000001110111 1216 0000001010010 1280 \
0000001010011 1344 0000001010100 1408 0000001010101 1472 0000001011010 1536 0000001011011 1600 0000001100100 1664 0000001100101 1728";

const ERWEITERT: &str = "00000001000 1792 00000001100 1856 00000001101 1920 000000010010 1984 000000010011 2048 000000010100 2112 \
000000010101 2176 000000010110 2240 000000010111 2304 000000011100 2368 000000011101 2432 000000011110 2496 000000011111 2560";

/// Nachschlagetabelle: 13 Bit Vorschau → (Länge, Lauf); Länge 0 = ungültig
type Tabelle = Vec<(u8, u16)>;

fn tabelle(texte: &[&str]) -> Tabelle {
    let mut t = vec![(0u8, 0u16); 1 << 13];
    for text in texte {
        let mut w = text.split_whitespace();
        while let (Some(code), Some(lauf)) = (w.next(), w.next()) {
            let n = code.len();
            let bits = usize::from_str_radix(code, 2).unwrap_or(0);
            let lauf: u16 = lauf.parse().unwrap_or(0);
            for rest in 0..1usize << (13 - n) {
                t[bits << (13 - n) | rest] = (n as u8, lauf);
            }
        }
    }
    t
}

fn tabellen() -> &'static (Tabelle, Tabelle) {
    static T: OnceLock<(Tabelle, Tabelle)> = OnceLock::new();
    T.get_or_init(|| (tabelle(&[WEISS, ERWEITERT]), tabelle(&[SCHWARZ, ERWEITERT])))
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn vorschau(&self, n: usize) -> u32 {
        let mut v = 0u32;
        for k in 0..n {
            let p = self.pos + k;
            let b = self.d.get(p / 8).map_or(0, |&b| u32::from(b >> (7 - p % 8) & 1));
            v = v << 1 | b;
        }
        v
    }
    fn weiter(&mut self, n: usize) {
        self.pos += n;
    }
    fn ende(&self) -> bool {
        self.pos >= self.d.len() * 8
    }
    fn ausrichten(&mut self) {
        self.pos = self.pos.div_ceil(8) * 8;
    }
    /// Zeilenende (EOL, 000000000001, mit Füllbits davor) überspringen
    fn eol_weg(&mut self) -> bool {
        let start = self.pos;
        let mut nullen = 0;
        while !self.ende() && self.vorschau(1) == 0 && nullen < 64 {
            self.pos += 1;
            nullen += 1;
        }
        if nullen >= 11 && !self.ende() {
            self.pos += 1;
            return true;
        }
        self.pos = start;
        false
    }
}

/// Lauflänge einer Farbe (Aufbaucodes + Abschlusscode); None = Fehler
fn lauf(b: &mut Bits, schwarz: bool) -> Option<usize> {
    let (w, s) = tabellen();
    let t = if schwarz { s } else { w };
    let mut summe = 0usize;
    loop {
        let (n, l) = t[b.vorschau(13) as usize];
        if n == 0 {
            return None;
        }
        b.weiter(usize::from(n));
        summe += usize::from(l);
        if l < 64 {
            return Some(summe);
        }
        if summe > 1 << 20 {
            return None;
        }
    }
}

/// Modus der zweidimensionalen Kodierung
enum Modus {
    Durchlauf,
    Waagrecht,
    Senkrecht(i32),
}

fn modus(b: &mut Bits) -> Option<Modus> {
    const CODES: [(u32, usize, i8); 9] = [(1, 1, 0), (0b011, 3, 1), (0b010, 3, -1), (0b001, 3, 9), (0b0001, 4, 8), (0b000011, 6, 2), (0b000010, 6, -2), (0b0000011, 7, 3), (0b0000010, 7, -3)];
    for (code, n, m) in CODES {
        if b.vorschau(n) == code {
            b.weiter(n);
            return Some(match m {
                9 => Modus::Waagrecht,
                8 => Modus::Durchlauf,
                d => Modus::Senkrecht(i32::from(d)),
            });
        }
    }
    None
}

/// Eine Zeile eindimensional: Farbwechsel-Stellen
fn zeile_1d(b: &mut Bits, spalten: usize, wechsel: &mut Vec<usize>) -> Option<()> {
    let mut x = 0;
    let mut schwarz = false;
    while x < spalten {
        x = (x + lauf(b, schwarz)?).min(spalten);
        wechsel.push(x);
        // Läufe der Länge 0 kommen nicht voran: kaputte Zeile begrenzen
        if wechsel.len() > spalten + 2 {
            return None;
        }
        schwarz = !schwarz;
    }
    Some(())
}

/// Eine Zeile zweidimensional gegen die Bezugszeile `bezug`
fn zeile_2d(b: &mut Bits, spalten: usize, bezug: &[usize], wechsel: &mut Vec<usize>) -> Option<()> {
    let mut a0: isize = -1;
    let mut schwarz = false;
    let mut i = 0usize;
    while (a0.max(0) as usize) < spalten {
        // b1: erster Wechsel der Bezugszeile rechts von a0 zur Gegenfarbe
        // (gerade Stellen: Wechsel nach Schwarz)
        while i > 0 && bezug.get(i - 1).is_some_and(|&p| p as isize > a0) {
            i -= 1;
        }
        while i < bezug.len() && (bezug[i] as isize <= a0 || (i % 2 == 1) != schwarz) {
            i += 1;
        }
        let b1 = bezug.get(i).copied().unwrap_or(spalten);
        let b2 = bezug.get(i + 1).copied().unwrap_or(spalten);
        // Läufe der Länge 0 bzw. V0 ohne Fortschritt: kaputte Zeile begrenzen
        if wechsel.len() > spalten + 2 {
            return None;
        }
        match modus(b)? {
            Modus::Durchlauf => a0 = b2 as isize,
            Modus::Waagrecht => {
                let start = a0.max(0) as usize;
                let a1 = (start + lauf(b, schwarz)?).min(spalten);
                let a2 = (a1 + lauf(b, !schwarz)?).min(spalten);
                wechsel.push(a1);
                wechsel.push(a2);
                a0 = a2 as isize;
            }
            Modus::Senkrecht(d) => {
                let a1 = (b1 as isize + d as isize).clamp(0, spalten as isize);
                if a1 < a0.max(0) {
                    return None;
                }
                wechsel.push(a1 as usize);
                a0 = a1;
                schwarz = !schwarz;
            }
        }
    }
    Some(())
}

/// Dekodieren: höchstens `max` Byte Ergebnis.
pub fn dekodieren(d: &[u8], p: &Parameter, max: usize) -> Vec<u8> {
    let spalten = p.spalten.clamp(1, 1 << 16);
    let breite = spalten.div_ceil(8);
    let mut aus: Vec<u8> = Vec::new();
    let mut b = Bits { d, pos: 0 };
    let mut bezug: Vec<usize> = Vec::new();
    let mut wechsel: Vec<usize> = Vec::new();
    let grenze = if p.zeilen > 0 { p.zeilen } else { usize::MAX };
    let mut n = 0;
    while n < grenze && !b.ende() && aus.len() + breite <= max {
        if p.byte_ausgerichtet {
            b.ausrichten();
        }
        // EOL (Gruppe 3) bzw. EOFB (zwei EOL, Gruppe 4)
        let mut eols = 0;
        while b.eol_weg() {
            eols += 1;
            if p.byte_ausgerichtet {
                b.ausrichten();
            }
        }
        if (p.k < 0 && eols > 0) || eols >= 2 || b.ende() {
            break;
        }
        wechsel.clear();
        let zweidim = match p.k {
            k if k < 0 => true,
            0 => false,
            _ => {
                let tag = b.vorschau(1);
                b.weiter(1);
                tag == 0
            }
        };
        let ok = if zweidim { zeile_2d(&mut b, spalten, &bezug, &mut wechsel) } else { zeile_1d(&mut b, spalten, &mut wechsel) };
        if ok.is_none() {
            break;
        }
        // Zeile füllen: Weiss bis zum ersten Wechsel, dann abwechselnd
        let mut z = vec![if p.schwarz_ist_1 { 0u8 } else { 0xFF }; breite];
        let mut x = 0;
        let mut schwarz = false;
        for &w in wechsel.iter().chain(std::iter::once(&spalten)) {
            let w = w.min(spalten);
            if schwarz {
                for k in x..w {
                    z[k / 8] ^= 0x80 >> (k % 8);
                }
            }
            x = x.max(w);
            schwarz = !schwarz;
        }
        aus.extend_from_slice(&z);
        std::mem::swap(&mut bezug, &mut wechsel);
        n += 1;
    }
    // fehlende Zeilen weiss
    while n < p.zeilen && aus.len() + breite <= max {
        aus.extend(std::iter::repeat_n(if p.schwarz_ist_1 { 0u8 } else { 0xFF }, breite));
        n += 1;
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vorlage wie in der Erzeugung (Pillow/libtiff, Gruppe 3 und 4):
    /// lange Läufe (erweiterte Aufbaucodes), leere Zeilen, Muster
    fn schwarz(x: usize, y: usize) -> bool {
        match y % 10 {
            0 => (2500..2510).contains(&x),
            1 => x < 1900,
            2 => false,
            _ => (x * 7 + y * 13) % 97 < 30 || (x / 3 + y) % 11 == 0,
        }
    }

    fn pruefen(d: &[u8], k: i32) {
        let (w, h) = (2600, 40);
        let p = Parameter { k, spalten: w, zeilen: h, byte_ausgerichtet: false, schwarz_ist_1: false };
        let aus = dekodieren(d, &p, usize::MAX);
        let breite = w.div_ceil(8);
        assert_eq!(aus.len(), breite * h, "K {k}: Länge");
        for y in 0..h {
            for x in 0..w {
                let bit = aus[y * breite + x / 8] >> (7 - x % 8) & 1;
                assert_eq!(bit == 0, schwarz(x, y), "K {k}: Bildpunkt ({x}, {y})");
            }
        }
    }

    #[test]
    fn gruppe_3_und_4() {
        pruefen(include_bytes!("../tests/pdf/ccitt_g4.bin"), -1);
        pruefen(include_bytes!("../tests/pdf/ccitt_g3.bin"), 0);
        pruefen(include_bytes!("../tests/pdf/ccitt_g3_2d.bin"), 1);
    }

    /// Review Y4: Läufe der Länge 0 (weiss 00110101, schwarz 0000110111)
    /// kommen nicht voran – die Zeile endet begrenzt statt endlos zu wachsen.
    #[test]
    fn laeufe_der_laenge_null_begrenzt() {
        let mut bits = String::new();
        for _ in 0..20_000 {
            bits.push_str("001101010000110111");
        }
        let d: Vec<u8> = bits.as_bytes().chunks(8).map(|c| c.iter().fold(0u8, |a, &b| a << 1 | (b - b'0')).wrapping_shl(8 - c.len() as u32)).collect();
        // 1D: die erste Zeile ist kaputt (kein Fortschritt) → Ende
        let p = Parameter { k: 0, spalten: 100, zeilen: 0, byte_ausgerichtet: false, schwarz_ist_1: false };
        assert!(dekodieren(&d, &p, 1 << 20).len() <= 13 * 4, "K 0");
        // 2D: dieselben Bits sind gültige Modi – Ergebnis bleibt unter `max`
        let p = Parameter { k: -1, ..p };
        assert!(dekodieren(&d, &p, 1 << 16).len() <= 1 << 16, "K -1");
    }

    #[test]
    fn grenze_und_schwarz_ist_1() {
        let d = include_bytes!("../tests/pdf/ccitt_g4.bin");
        let p = Parameter { k: -1, spalten: 2600, zeilen: 40, byte_ausgerichtet: false, schwarz_ist_1: true };
        let aus = dekodieren(d, &p, 325 * 3);
        assert_eq!(aus.len(), 325 * 3, "nur drei Zeilen");
        // Zeile 1: Schwarz 0–1899 → mit BlackIs1 Einsen
        assert_eq!(aus[325], 0xFF);
        assert_eq!(aus[325 + 300] & 0x80, 0);
        // kaputte Daten: kein Absturz, fehlende Zeilen weiss
        let p = Parameter { k: -1, spalten: 100, zeilen: 5, byte_ausgerichtet: false, schwarz_ist_1: false };
        assert_eq!(dekodieren(&[0, 0, 0x55, 0xAA], &p, usize::MAX).len(), 13 * 5);
    }
}
