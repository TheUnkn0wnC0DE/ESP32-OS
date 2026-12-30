//! Optionaler Hardware-Kodierer für Bildschirmfoto und Fernbedienung.

use std::sync::OnceLock;

type Kodierer = fn(&[u16], usize, usize) -> Result<Vec<u8>, String>;
static KODIERER: OnceLock<Kodierer> = OnceLock::new();

pub fn kodierer_setzen(f: Kodierer) {
    let _ = KODIERER.set(f);
}

pub fn kodieren(pixel: &[u16], breite: usize, hoehe: usize) -> Option<Vec<u8>> {
    let kodierer = KODIERER.get()?;
    if breite % 16 != 0 || hoehe % 16 != 0 {
        return None;
    }
    match kern::geschuetzt(|| kodierer(pixel, breite, hoehe)) {
        Ok(bild) => Some(bild),
        Err(fehler) => {
            kern::sys::debug_text(&format!("JPEG: {fehler}; verlustfreie Ausgabe\n"));
            None
        }
    }
}

pub fn streifen_kodieren(pixel: &[u16], breite: usize, hoehe: usize) -> Option<Vec<u8>> {
    if breite % 16 == 0 && hoehe % 16 == 0 {
        return kodieren(pixel, breite, hoehe);
    }
    if KODIERER.get().is_none() {
        return None;
    }
    match auffuellen(pixel, breite, hoehe) {
        Some((puffer, b, h)) => kodieren(&puffer, b, h),
        None => {
            kern::sys::debug_text("JPEG: Streifen kann nicht aufgefüllt werden\n");
            None
        }
    }
}

fn auffuellen(pixel: &[u16], breite: usize, hoehe: usize) -> Option<(Vec<u16>, usize, usize)> {
    if breite == 0 || hoehe == 0 || breite.checked_mul(hoehe)? != pixel.len() {
        return None;
    }
    let b = breite.checked_add(15)? / 16 * 16;
    let h = hoehe.checked_add(15)? / 16 * 16;
    let mut puffer = Vec::new();
    puffer.try_reserve_exact(b.checked_mul(h)?).ok()?;
    for y in 0..h {
        let zeile = &pixel[y.min(hoehe - 1) * breite..][..breite];
        puffer.extend_from_slice(zeile);
        puffer.resize(puffer.len() + b - breite, zeile[breite - 1]);
    }
    Some((puffer, b, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streifen_auf_mcu_groesse_auffuellen() {
        let (p, b, h) = auffuellen(&[1, 2, 3, 4, 5, 6], 3, 2).unwrap();
        assert_eq!((b, h), (16, 16));
        assert_eq!(&p[..16], &[1, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3]);
        assert_eq!(&p[16..19], &[4, 5, 6]);
        assert_eq!(&p[240..], &p[16..32]);
        assert!(auffuellen(&[], 0, 0).is_none());
    }
}
