//! Zeichenhilfen des Sperrbildschirms (Z56): alles in einen RGB565-Puffer,
//! dann in einem Aufruf ins Fenster (wie der Desktop). Grosse Uhr in
//! Segmentziffern (glatte Kanten statt vergrösserter 8×16-Schrift),
//! halbdurchsichtige Pillen und Kreise über dem abgedunkelten Hintergrund.

use kern::grafik::{Puffer, von565, zu565};

/// Bildpunkt `i` mit `farbe` mischen (`alpha` 0–255).
fn mischen(p: &mut Puffer, i: usize, farbe: u32, alpha: u32) {
    let u = von565(p.px[i]);
    let k = |s: u32| ((farbe >> s & 255) * alpha + (u >> s & 255) * (255 - alpha)) / 255;
    p.px[i] = zu565(k(16) << 16 | k(8) << 8 | k(0));
}

/// Waagrechte Linie (x0..x1) in Zeile y mischen.
fn zeile(p: &mut Puffer, x0: i32, x1: i32, y: i32, farbe: u32, alpha: u32) {
    if y < 0 || y >= p.h as i32 {
        return;
    }
    for x in x0.max(0)..x1.min(p.w as i32) {
        let i = y as usize * p.w + x as usize;
        if alpha >= 255 {
            p.px[i] = zu565(farbe);
        } else {
            mischen(p, i, farbe, alpha);
        }
    }
}

/// Ganzen Puffer abdunkeln: oben `oben`, unten `unten` (von 255 Helligkeit).
pub fn abdunkeln(p: &mut Puffer, oben: u32, unten: u32) {
    let h = p.h.max(1) as u32;
    for y in 0..p.h {
        let f = (oben as i64 + (unten as i64 - oben as i64) * y as i64 / h as i64).clamp(0, 255) as u32;
        for i in y * p.w..(y + 1) * p.w {
            let c = von565(p.px[i]);
            let k = |s: u32| (c >> s & 255) * f / 255;
            p.px[i] = zu565(k(16) << 16 | k(8) << 8 | k(0));
        }
    }
}

/// Ab Zeile `ab` nach unten immer dunkler (Schrift auf Fotos, Z79);
/// `staerke` 0–255 an der Unterkante.
pub fn schatten_unten(p: &mut Puffer, ab: i32, staerke: u32) {
    let (ab, h) = (ab.max(0), p.h as i32);
    for y in ab..h {
        let a = staerke * (y - ab + 1) as u32 / (h - ab).max(1) as u32;
        zeile(p, 0, p.w as i32, y, 0, a);
    }
}

/// Gefülltes Rechteck mit runden Ecken (Radius `r`), gemischt.
pub fn pille(p: &mut Puffer, x: i32, y: i32, w: i32, h: i32, r: i32, farbe: u32, alpha: u32) {
    let r = r.min(w / 2).min(h / 2).max(0);
    for yy in 0..h {
        // Abstand zur nächsten Ecke (Kreis)
        let dy = if yy < r { r - yy } else if yy >= h - r { yy - (h - r) + 1 } else { 0 };
        let ein = if dy > 0 { r - ((r * r - dy * dy).max(0) as f32).sqrt() as i32 } else { 0 };
        zeile(p, x + ein, x + w - ein, y + yy, farbe, alpha);
    }
}

/// Kreis um (cx, cy): gefüllt oder als Ring der Dicke `d`.
pub fn kreis(p: &mut Puffer, cx: i32, cy: i32, r: i32, d: Option<i32>, farbe: u32, alpha: u32) {
    for yy in -r..=r {
        let a = ((r * r - yy * yy).max(0) as f32).sqrt() as i32;
        match d {
            None => zeile(p, cx - a, cx + a + 1, cy + yy, farbe, alpha),
            Some(d) => {
                let ri = r - d;
                let b = if yy.abs() < ri { ((ri * ri - yy * yy).max(0) as f32).sqrt() as i32 } else { -1 };
                if b < 0 {
                    zeile(p, cx - a, cx + a + 1, cy + yy, farbe, alpha);
                } else {
                    zeile(p, cx - a, cx - b, cy + yy, farbe, alpha);
                    zeile(p, cx + b + 1, cx + a + 1, cy + yy, farbe, alpha);
                }
            }
        }
    }
}

/// Text (Schrift 8×16, `faktor`-fach) in den Puffer.
pub fn text(p: &mut Puffer, x: i32, y: i32, s: &str, farbe: u32, faktor: i32) {
    let n = s.chars().count();
    let zeichen = kern::schrift::zeichen(s.as_bytes(), kern::schrift::Kodierung::Utf8, false, n);
    let c = zu565(farbe);
    let mut z = kern::grafik::Zeichner::neu(p);
    kern::schrift::zeichnen(&zeichen, kern::schrift::Kodierung::Utf8, faktor, x, y, &mut |rx, ry, rw, rh| z.fuellen565(rx, ry, rw, rh, c), None);
}

/// Breite eines Texts in Bildpunkten.
pub fn text_breite(s: &str, faktor: i32) -> i32 {
    8 * faktor * s.chars().count() as i32
}

/// Text waagrecht mittig in `w`.
pub fn mitte(p: &mut Puffer, w: i32, y: i32, s: &str, farbe: u32, faktor: i32) {
    text(p, (w - text_breite(s, faktor)) / 2, y, s, farbe, faktor);
}

/// Segmente der Ziffern 0–9 (a oben, b rechts oben, c rechts unten, d unten,
/// e links unten, f links oben, g Mitte).
const SEGMENTE: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];

/// Grösse einer Segmentziffer (Breite, Höhe, Strich) für die Höhe `h`.
fn masse(h: i32) -> (i32, i32, i32) {
    (h * 52 / 100, h, (h / 10).max(3))
}

/// Breite von `s` (Ziffern, „:“) in Segmentschrift der Höhe `h`.
pub fn ziffern_breite(s: &str, h: i32) -> i32 {
    let (zw, _, t) = masse(h);
    // ohne den Abstand nach der letzten Ziffer
    let ende = if s.ends_with(|c: char| c.is_ascii_digit()) { 2 * t } else { 0 };
    s.chars().map(|c| if c == ':' { 3 * t } else { zw + 2 * t }).sum::<i32>() - ende
}

/// Uhrzeit in Segmentziffern (Strich-Enden abgeschrägt).
pub fn ziffern(p: &mut Puffer, x: i32, y: i32, s: &str, h: i32, farbe: u32) {
    let (zw, zh, t) = masse(h);
    let halb = t / 2;
    let mut x = x;
    for c in s.chars() {
        if c == ':' {
            let r = (t * 6 / 10).max(2);
            kreis(p, x + 3 * t / 2, y + zh * 32 / 100, r, None, farbe, 255);
            kreis(p, x + 3 * t / 2, y + zh * 70 / 100, r, None, farbe, 255);
            x += 3 * t;
            continue;
        }
        let seg = c.to_digit(10).map_or(0x40, |d| SEGMENTE[d as usize]);
        // waagrechtes Segment ab (sx, sy) der Länge l
        let waag = |p: &mut Puffer, sx: i32, sy: i32, l: i32| {
            for i in 0..t {
                let ein = (i - halb).abs();
                zeile(p, sx + ein + 1, sx + l - ein - 1, sy + i, farbe, 255);
            }
        };
        let mitte_y = y + (zh - t) / 2;
        if seg & 0x01 != 0 {
            waag(p, x, y, zw);
        }
        if seg & 0x40 != 0 {
            waag(p, x, mitte_y, zw);
        }
        if seg & 0x08 != 0 {
            waag(p, x, y + zh - t, zw);
        }
        // senkrechte Segmente: (Seite, oben?)
        for (bit, rechts, oben) in [(0x02, true, true), (0x04, true, false), (0x10, false, false), (0x20, false, true)] {
            if seg & bit == 0 {
                continue;
            }
            let sx = if rechts { x + zw - t } else { x };
            let (y0, y1) = if oben { (y, mitte_y + halb) } else { (mitte_y + halb, y + zh) };
            for yy in y0..y1 {
                // Enden spitz zulaufen lassen
                let ende = (yy - y0).min(y1 - 1 - yy);
                let ein = if ende < halb { halb - ende } else { 0 };
                zeile(p, sx + ein, sx + t - ein, yy, farbe, 255);
            }
        }
        x += zw + 2 * t;
    }
}

/// Schloss-Symbol (Bügel und Körper), Mitte unten bei (cx, y + 28).
pub fn schloss(p: &mut Puffer, cx: i32, y: i32, farbe: u32) {
    kreis(p, cx, y + 9, 9, Some(3), farbe, 255);
    // untere Hälfte des Bügels weg: Körper deckt sie
    pille(p, cx - 12, y + 10, 24, 18, 3, farbe, 255);
    kreis(p, cx, y + 18, 2, None, 0x202838, 255);
}

/// Akku-Symbol (20 × 10) mit Füllstand `prozent`.
pub fn akku(p: &mut Puffer, x: i32, y: i32, prozent: u8, farbe: u32) {
    let mut z = kern::grafik::Zeichner::neu(p);
    let c = zu565(farbe);
    z.fuellen565(x, y, 18, 1, c);
    z.fuellen565(x, y + 9, 18, 1, c);
    z.fuellen565(x, y, 1, 10, c);
    z.fuellen565(x + 17, y, 1, 10, c);
    z.fuellen565(x + 18, y + 3, 2, 4, c);
    let f = if prozent < 20 { 0xFF6060 } else { 0x70E080 };
    z.fuellen565(x + 2, y + 2, (14 * i32::from(prozent.min(100)) / 100).max(1), 6, zu565(f));
}

/// Glocke (Wecker), 12 × 12.
pub fn glocke(p: &mut Puffer, x: i32, y: i32, farbe: u32) {
    for zeile_i in 0..9i32 {
        let halb = if zeile_i < 4 { 2 + zeile_i } else { 5 + (zeile_i - 4) / 3 };
        zeile(p, x + 6 - halb, x + 6 + halb, y + zeile_i, farbe, 255);
    }
    zeile(p, x, x + 12, y + 9, farbe, 255);
    zeile(p, x + 5, x + 7, y + 11, farbe, 255);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segmentziffern_und_formen() {
        let mut p = Puffer::neu(200, 120, 0);
        ziffern(&mut p, 0, 0, "08:", 100, 0xFFFFFF);
        let weiss = zu565(0xFFFFFF);
        // „0“: oberes Segment gesetzt, Mitte (g) frei; „8“: Mitte gesetzt
        let (zw, _, t) = masse(100);
        assert_eq!(p.px[(t / 2) as usize * 200 + (zw / 2) as usize], weiss);
        assert_ne!(p.px[50 * 200 + (zw / 2) as usize], weiss);
        assert_eq!(p.px[50 * 200 + (zw + 2 * t + zw / 2) as usize], weiss);
        assert_eq!(ziffern_breite("08:", 100), 2 * (zw + 2 * t) + 3 * t);
        // Pille: Ecke frei, Mitte gefüllt; Ring: Mitte frei
        let mut q = Puffer::neu(40, 40, 0);
        pille(&mut q, 0, 0, 40, 20, 10, 0xFFFFFF, 255);
        assert_eq!(q.px[0], 0);
        assert_eq!(q.px[10 * 40 + 20], weiss);
        let mut q = Puffer::neu(40, 40, 0);
        kreis(&mut q, 20, 20, 10, Some(3), 0xFFFFFF, 255);
        assert_eq!(q.px[20 * 40 + 20], 0);
        assert_eq!(q.px[20 * 40 + 11], weiss);
        // Abdunkeln auf die Hälfte
        let mut q = Puffer::neu(2, 2, 0xFFFFFF);
        abdunkeln(&mut q, 128, 128);
        assert!(von565(q.px[0]) & 255 < 140);
    }
}
