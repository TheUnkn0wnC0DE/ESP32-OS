//! Logo von ESP32-OS: ein „E“ aus einem gefalteten Band in drei Blautönen.
//! Es steht in allen Stilen ausser „KolibriOS“ – dort bleibt der Kolibri.
//! Auf dem Gerät gerechnet, scharf in jeder Grösse.

use kolibri::dekoder::Rgba;

type P = (f32, f32);

/// Flächen des Bands im Feld 64 × 64 (konvexe Vielecke) mit ihrem Ton.
const BAND: [(&[P], usize); 4] = [
    (&[(26.0, 8.0), (56.0, 8.0), (43.0, 21.0), (13.0, 21.0)], 0),
    (&[(13.0, 21.0), (26.0, 21.0), (26.0, 43.0), (13.0, 43.0)], 1),
    (&[(13.0, 25.5), (47.0, 25.5), (34.0, 38.5), (13.0, 38.5)], 1),
    (&[(13.0, 43.0), (43.0, 43.0), (56.0, 56.0), (26.0, 56.0)], 2),
];

/// Unterteilung je Punkt und Richtung für glatte Kanten.
const FEIN: i32 = 6;

fn darin(v: &[P], p: P) -> bool {
    // im Uhrzeigersinn: der Punkt liegt rechts von jeder Kante
    (0..v.len()).all(|i| {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= 0.0
    })
}

/// Logo mit `g` × `g` Punkten in den Tönen des Designs.
pub fn logo(g: i32) -> Rgba {
    in_toenen(g, kern::thema::farben().dunkel)
}

/// Logo für hellen oder dunklen Grund.
pub fn in_toenen(g: i32, dunkel: bool) -> Rgba {
    let toene = if dunkel { [0x35D4FF, 0x179CF4, 0x0F6CC6] } else { [0x2BD0FF, 0x0A96F0, 0x005CB0] };
    let k = 64.0 / g as f32;
    let mut px = Vec::with_capacity((g * g) as usize);
    for y in 0..g {
        for x in 0..g {
            let (mut n, mut s) = (0u32, [0u32; 3]);
            for j in 0..FEIN * FEIN {
                let fein = |v: i32, i: i32| (v as f32 + (i as f32 + 0.5) / FEIN as f32) * k;
                let p = (fein(x, j % FEIN), fein(y, j / FEIN));
                if let Some((_, ton)) = BAND.iter().find(|b| darin(b.0, p)) {
                    let c = toene[*ton];
                    n += 1;
                    for (m, v) in s.iter_mut().enumerate() {
                        *v += c >> (16 - 8 * m) & 255;
                    }
                }
            }
            px.push(if n == 0 { 0 } else { (n * 255 / (FEIN * FEIN) as u32) << 24 | s[0] / n << 16 | s[1] / n << 8 | s[2] / n });
        }
    }
    Rgba { w: g as u32, h: g as u32, px, delay: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drei Töne, freie Ecken, oben und unten gleich viel (gespiegelt).
    #[test]
    fn band() {
        for g in [28, 48, 64] {
            let b = logo(g);
            let zeile = |y: i32| b.px[(y * g) as usize..((y + 1) * g) as usize].iter().map(|p| p >> 24).sum::<u32>();
            assert_eq!(b.px[0], 0);
            // die äusseren Arme (der mittlere ist kürzer)
            for y in 0..g * 20 / 64 {
                assert!(zeile(y).abs_diff(zeile(g - 1 - y)) <= 400, "{g}: Zeile {y}");
            }
            for ton in [0x2BD0FFu32, 0x0A96F0, 0x005CB0] {
                assert!(b.px.iter().any(|p| *p == 0xFF00_0000 | ton), "{g}: {ton:06x}");
            }
        }
    }
}
