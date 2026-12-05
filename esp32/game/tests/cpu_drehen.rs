//! Guition-Hänger (PPA blieb beim Laden von Seiten stehen): Die CPU
//! skaliert und dreht den Desktop selbst ([`drehen_skaliert`]). Bei ×2 muss
//! das Ergebnis genau dem bewährten Weg des Waveshare (S3,
//! [`drehen_verdoppelt`]) gleichen; bei ×1,25 (Guition) landet jeder
//! Panelpunkt der Bildfläche beim richtigen Quellpixel, die Ränder bleiben.
use pudding_core::present::{Layout, drehen_skaliert, drehen_verdoppelt};

const LEER: u16 = 0xDEAD;

fn quelle(w: usize, h: usize) -> Vec<u16> {
    (0..w * h).map(|i| ((i % w) as u16).wrapping_mul(31) ^ ((i / w) as u16).wrapping_mul(977) ^ 0x1234).collect()
}

fn alle_streifen(l: &Layout, src: &[u16], fb: &mut [u16]) {
    for k in 0..l.strips() {
        let (y0, y1) = l.strip(k);
        // SAFETY: fb hat panel_w × panel_h Pixel; Streifen innerhalb des Bildes.
        unsafe { drehen_skaliert(&src[y0 * l.w..y1 * l.w], y1 - y0, fb.as_mut_ptr(), y0, l) };
    }
}

#[test]
fn wie_drehen_verdoppelt_bei_faktor_2() {
    for flip in [false, true] {
        let l = Layout::new(640, 360, 720, 1280, flip);
        assert_eq!(l.scale16, 32);
        let src = quelle(640, 360);
        let mut alt = vec![LEER; 720 * 1280];
        let mut neu = vec![LEER; 720 * 1280];
        for k in 0..l.strips() {
            let (y0, y1) = l.strip(k);
            // SAFETY: wie oben; alt ist 4-Byte-ausgerichtet genug (u16-Vec,
            // gerade Spalten → drehen_verdoppelt schreibt u32 an gerade Stellen).
            unsafe { drehen_verdoppelt(&src[y0 * 640..y1 * 640], 640, y1 - y0, alt.as_mut_ptr(), y0, 720, flip) };
        }
        alle_streifen(&l, &src, &mut neu);
        assert!(alt == neu, "×2, flip {flip}: anders als drehen_verdoppelt");
    }
}

#[test]
fn guition_faktor_1_25_mit_raendern() {
    for flip in [false, true] {
        let l = Layout::new(640, 360, 480, 800, flip);
        assert_eq!(l.scale16, 20, "×1,25");
        let (bb, bh) = (l.scaled(640), l.scaled(360));
        let (lang, kurz) = (l.margin_long(), l.margin_short());
        assert_eq!((bb, bh, lang, kurz), (800, 450, 0, 15));
        let src = quelle(640, 360);
        let mut fb = vec![LEER; 480 * 800];
        alle_streifen(&l, &src, &mut fb);
        for zeile in 0..800 {
            for spalte in 0..480 {
                let p = fb[zeile * 480 + spalte];
                let in_bild = spalte >= kurz && spalte < kurz + bh && zeile >= lang && zeile < lang + bb;
                if !in_bild {
                    assert_eq!(p, LEER, "Rand beschrieben bei ({spalte}, {zeile}), flip {flip}");
                    continue;
                }
                // zurück nach quer: 90°: (X, Y) → (kurz + Y, lang + B − 1 − X)
                let (xs, ys) = if flip { (zeile - lang, kurz + bh - 1 - spalte) } else { (lang + bb - 1 - zeile, spalte - kurz) };
                let (x, y) = (xs * 16 / 20, ys * 16 / 20);
                assert_eq!(p, src[y * 640 + x], "Pixel ({spalte}, {zeile}) flip {flip}: erwartet Quelle ({x}, {y})");
            }
        }
    }
}
