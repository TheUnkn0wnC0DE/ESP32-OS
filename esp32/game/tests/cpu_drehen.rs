//! Guition-Hänger (PPA blieb beim Laden von Seiten stehen): Die CPU
//! skaliert und dreht den Desktop selbst ([`drehen_skaliert`]). Bei ×2 muss
//! das Ergebnis genau dem bewährten Weg des Waveshare (S3,
//! [`drehen_verdoppelt`]) gleichen; bei ×1,25 (Guition) landet jeder
//! Panelpunkt der Bildfläche bei der richtigen Stelle der Quelle (zwischen
//! den Nachbarn gemischt), die Ränder bleiben.
use pudding_core::present::{Layout, drehen_skaliert, drehen_verdoppelt};

const LEER: u16 = 0xDEAD;

fn quelle(w: usize, h: usize) -> Vec<u16> {
    (0..w * h).map(|i| ((i % w) as u16).wrapping_mul(31) ^ ((i / w) as u16).wrapping_mul(977) ^ 0x1234).collect()
}

fn alle_streifen(l: &Layout, src: &[u16], fb: &mut [u16]) {
    for k in 0..l.strips() {
        let (y0, y1) = l.strip(k);
        // SAFETY: fb hat panel_w × panel_h Pixel; Streifen innerhalb des Bildes.
        unsafe { drehen_skaliert(&src[y0 * l.w..y1 * l.w], y1 - y0, fb.as_mut_ptr(), y0, l, true) };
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
                // Lage in der Vierergruppe: 0; 0,75; 1,5; 2,25; 3
                let lage = |d: usize| (d / 5 * 4 + d % 5 * 3 / 4, d % 5 * 3 % 4);
                let ((x, fx), (y, fy)) = (lage(xs), lage(ys));
                let kanal = |p: u16| [p >> 11, p >> 5 & 63, p & 31].map(i32::from);
                let q = |dx: usize, dy: usize| kanal(src[(y + dy).min(359) * 640 + (x + dx).min(639)]);
                let ist = kanal(p);
                for k in 0..3 {
                    let (fx, fy) = (fx as i32, fy as i32);
                    let s = q(0, 0)[k] * (4 - fx) * (4 - fy) + q(1, 0)[k] * fx * (4 - fy) + q(0, 1)[k] * (4 - fx) * fy + q(1, 1)[k] * fx * fy;
                    // gerundet, höchstens zwei Stufen daneben
                    assert!((ist[k] * 16 - s).abs() <= 32, "Pixel ({spalte}, {zeile}) flip {flip}, Kanal {k}: {} statt {}/16", ist[k], s);
                }
            }
        }
    }
}

/// Eine einfarbige Fläche bleibt genau so, und jede Farbe kommt durch.
#[test]
fn guition_flaechen_bleiben() {
    let l = Layout::new(640, 360, 480, 800, false);
    for farbe in (0..=u16::MAX).step_by(257) {
        let src = vec![farbe; 640 * 8];
        let mut fb = vec![LEER; 480 * 800];
        // SAFETY: fb hat panel_w × panel_h Pixel.
        unsafe { drehen_skaliert(&src, 8, fb.as_mut_ptr(), 16, &l, true) };
        let n = fb.iter().filter(|&&p| p == farbe).count();
        assert!(n >= 800 * 10 && fb.iter().all(|&p| p == farbe || p == LEER), "{farbe:04x}: {n}");
    }
}
