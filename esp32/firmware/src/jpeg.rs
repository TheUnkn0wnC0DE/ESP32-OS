//! Hardware-JPEG (P2) für `kolibri::dekoder`: JPEG-Einheit des ESP32-P4 über
//! `komponenten/esp32os/jpeg.c`. Die Einheit liefert YUV444 (bzw. grau); die
//! Umrechnung nach RGB (`kolibri::jpegraster`) hat den vollen JFIF-Bereich
//! (die DMA2D-Farbumrechnung rechnet mit TV-Bereich und übersättigt).
//! Progressive JPEGs kann die Einheit nicht (Treiber: nur Baseline) →
//! `None`, der Dekoder nimmt dann die Software.

use core::ffi::c_void;
use kolibri::dekoder::{Abnehmer, Rgba};
use kolibri::jpegraster::{Raster, YUV_LAGE, ycbcr};

unsafe extern "C" {
    fn esp32os_jpeg_dekodieren(
        daten: *const u8,
        laenge: u32,
        dicht: bool,
        ziel: *mut c_void,
        fertig: extern "C" fn(*mut c_void, *const u8, u32, u32, u32, u32),
    ) -> i32;
    fn esp32os_jpeg_kodieren(pixel: *const u16, breite: u32, hoehe: u32, qualitaet: u8, ausgabe: *mut *mut u8, laenge: *mut u32) -> i32;
    fn esp32os_jpeg_kodiert_frei(p: *mut c_void);
}

/// RGB565 mit der JPEG-Einheit kodieren.
pub fn kodieren(pixel: &[u16], breite: usize, hoehe: usize) -> Result<Vec<u8>, String> {
    if breite.checked_mul(hoehe) != Some(pixel.len()) || breite > u32::MAX as usize || hoehe > u32::MAX as usize {
        return Err("ungültige Bildmasse".into());
    }
    let (mut ausgabe, mut laenge) = (core::ptr::null_mut(), 0);
    // SAFETY: Der Puffer bleibt während des synchronen Aufrufs gültig.
    let r = unsafe { esp32os_jpeg_kodieren(pixel.as_ptr(), breite as u32, hoehe as u32, 85, &mut ausgabe, &mut laenge) };
    if r != 0 {
        return Err(format!("JPEG-Kodierer: {r:#x}"));
    }
    if ausgabe.is_null() || laenge < 4 {
        if !ausgabe.is_null() {
            unsafe { esp32os_jpeg_kodiert_frei(ausgabe.cast()) };
        }
        return Err("JPEG-Kodierer: ungültige Ausgabe".into());
    }
    let mut bild = Vec::new();
    let reserviert = bild.try_reserve_exact(laenge as usize).is_ok();
    if reserviert {
        // SAFETY: Die C-Funktion liefert `laenge` gültige Bytes.
        bild.extend_from_slice(unsafe { core::slice::from_raw_parts(ausgabe, laenge as usize) });
    }
    unsafe { esp32os_jpeg_kodiert_frei(ausgabe.cast()) };
    if !reserviert {
        return Err("JPEG-Kodierer: kein Speicher für Ausgabe".into());
    }
    if !bild.starts_with(&[0xff, 0xd8]) || !bild.ends_with(&[0xff, 0xd9]) {
        return Err("JPEG-Kodierer: ungültiges JPEG".into());
    }
    Ok(bild)
}

/// `n` Byte für die Ausgabe der Einheit (1280 × 720: 2,8 MB): `KernAlloc` nimmt
/// sie aus dem Speicher der Programme, wenn dem Heap des Systems danach zu wenig
/// bliebe. Ohne das rechnete die Software das Hintergrundbild
/// beim Start 2,7 s lang (Waveshare, 25.12.).
#[unsafe(no_mangle)]
extern "C" fn esp32os_jpeg_platz(n: usize) -> *mut c_void {
    kern::kern_abschnitt(|| {
        let mut v: Vec<u8> = Vec::new();
        if v.try_reserve_exact(n).is_err() {
            return core::ptr::null_mut();
        }
        core::mem::ManuallyDrop::new(v).as_mut_ptr().cast()
    })
}

/// # Safety
/// `p` und `n` wie bei [`esp32os_jpeg_platz`], genau einmal.
#[unsafe(no_mangle)]
unsafe extern "C" fn esp32os_jpeg_platz_frei(p: *mut c_void, n: usize) {
    // SAFETY: laut Vertrag.
    kern::kern_abschnitt(|| drop(unsafe { Vec::<u8>::from_raw_parts(p.cast(), 0, n) }));
}

/// ESP-IDF-Codes, mit denen der Treiber progressive JPEGs ablehnt.
pub const NICHT_GEFUNDEN: i32 = 0x105;
pub const NICHT_UNTERSTUETZT: i32 = 0x106;

struct Ziel {
    bild: Option<Rgba>,
    lage: [usize; 3],
}

extern "C" fn fertig(ziel: *mut c_void, px: *const u8, w: u32, h: u32, zb: u32, bpp: u32) {
    // SAFETY: `ziel` zeigt auf das `Ziel` des Aufrufers (gleicher Faden);
    // `px` hat zb × h × bpp Bytes (jpeg.c, Zeilen auf MCUs aufgerundet).
    let z = unsafe { &mut *(ziel as *mut Ziel) };
    let quelle = unsafe { core::slice::from_raw_parts(px, (zb * h * bpp) as usize) };
    let mut v: Vec<u32> = Vec::new();
    // Speicher knapp → kein Absturz, sondern „nicht dekodiert“
    if v.try_reserve_exact((w * h) as usize).is_err() {
        return;
    }
    for y in 0..h {
        farben(&quelle[(y * zb * bpp) as usize..((y * zb + w) * bpp) as usize], bpp, z.lage, &mut v);
    }
    z.bild = Some(Rgba { w, h, px: v, delay: 0 });
}

/// Eine Zeile der Einheit in RGB, angehängt an `v`
fn farben(zeile: &[u8], bpp: u32, [iy, iu, iv]: [usize; 3], v: &mut Vec<u32>) {
    if bpp == 1 {
        v.extend(zeile.iter().map(|&g| 0xFF00_0000 | u32::from(g) * 0x01_0101));
    } else {
        v.extend(zeile.chunks_exact(3).map(|p| ycbcr(p[iy], p[iu], p[iv])));
    }
}

/// 4:2:0 der Einheit: je zwei Punkte 3 Byte, eine Farbe und zweimal die
/// Helligkeit. Von zwei Zeilen trägt die obere die eine Farbe und die untere
/// die andere. Lage: (Farbe, Punkt links, Punkt rechts, oben steht Cb).
type DichtLage = (usize, usize, usize, bool);
const DICHT_LAGE: DichtLage = (0, 1, 2, true);

fn dicht_farben(zeile: &[u8], oben: &[u8], unten: &[u8], w: usize, (c, y0, y1, cb_oben): DichtLage, v: &mut Vec<u32>) {
    let (cb, cr) = if cb_oben { (oben, unten) } else { (unten, oben) };
    for ((p, u), k) in zeile.chunks_exact(3).zip(cb.chunks_exact(3)).zip(cr.chunks_exact(3)).take(w.div_ceil(2)) {
        v.extend([ycbcr(p[y0], u[c], k[c]), ycbcr(p[y1], u[c], k[c])]);
    }
    v.truncate(w);
}

/// Ziel von [`zeilen`]
struct ZeilenZiel<'a> {
    aus: Abnehmer<'a>,
    fertig: bool,
}

extern "C" fn zeilen_fertig(ziel: *mut c_void, px: *const u8, w: u32, h: u32, zb: u32, bpp: u32) {
    let dicht = bpp == 2;
    // SAFETY: wie in `fertig`; `dicht` hat zb × 1,5 Byte je Zeile.
    let z = unsafe { &mut *(ziel as *mut ZeilenZiel) };
    let zs = if dicht { zb / 2 * 3 } else { zb * bpp } as usize;
    let quelle = unsafe { core::slice::from_raw_parts(px, zs * if dicht { h.next_multiple_of(2) } else { h } as usize) };
    let mut v: Vec<u32> = Vec::new();
    if v.try_reserve_exact(w as usize + 1).is_err() {
        return;
    }
    for y in 0..h {
        v.clear();
        if dicht {
            let zeile = |y: u32| &quelle[y as usize * zs..][..zs];
            dicht_farben(zeile(y), zeile(y & !1), zeile(y | 1), w as usize, DICHT_LAGE, &mut v);
        } else {
            farben(&quelle[y as usize * zs..][..(w * bpp) as usize], bpp, YUV_LAGE, &mut v);
        }
        (z.aus)(y, &v);
    }
    z.fertig = true;
}

/// Haken für `kolibri::dekoder::jpeg_hw_zeilen_setzen`.
pub fn zeilen(d: &[u8], aus: Abnehmer) -> bool {
    let mut z = ZeilenZiel { aus, fertig: false };
    // SAFETY: Puffer gültig während des Aufrufs; der Rückruf schreibt in `z`.
    let r = unsafe { esp32os_jpeg_dekodieren(d.as_ptr(), d.len() as u32, true, (&raw mut z).cast(), zeilen_fertig) };
    if !z.fertig && r != NICHT_UNTERSTUETZT && r != NICHT_GEFUNDEN {
        log::warn!("JPEG HW: Fehler {r:#x} → Software");
    }
    z.fertig
}

/// Ziel von [`gerastert`]: RGB565 mit `w` Punkten je Zeile.
struct RasterZiel<'a> {
    w: usize,
    px: &'a mut [u16],
    /// Beginn des Umrechnens; None: nicht dazu gekommen
    ab: Option<i64>,
}

extern "C" fn raster_fertig(ziel: *mut c_void, px: *const u8, w: u32, h: u32, zb: u32, bpp: u32) {
    // SAFETY: wie in `fertig`.
    let z = unsafe { &mut *(ziel as *mut RasterZiel) };
    let quelle = unsafe { core::slice::from_raw_parts(px, (zb * h * bpp) as usize) };
    let ab = crate::hw::now_us();
    if w as usize != z.w || z.px.len() != z.w * h as usize {
        return;
    }
    let Some(r) = Raster::neu() else { return };
    r.bild(quelle, zb as usize, bpp as usize, z.w, z.px);
    z.ab = Some(ab);
}

/// Haken für `kolibri::dekoder::jpeg_hw_raster_setzen`.
pub fn gerastert(d: &[u8], w: usize, px: &mut [u16]) -> bool {
    let mut z = RasterZiel { w, px, ab: None };
    let t0 = crate::hw::now_us();
    // SAFETY: Puffer gültig während des Aufrufs; der Rückruf schreibt in `z`.
    let r = unsafe { esp32os_jpeg_dekodieren(d.as_ptr(), d.len() as u32, false, (&raw mut z).cast(), raster_fertig) };
    let t1 = crate::hw::now_us();
    match z.ab {
        Some(ab) => log::info!("JPEG HW: gerastert in {:.1} ms (Einheit {:.1}, Umrechnen {:.1})", (t1 - t0) as f32 / 1000.0, (ab - t0) as f32 / 1000.0, (t1 - ab) as f32 / 1000.0),
        None => log::info!("JPEG HW: Rastern geht nicht ({r:#x}) → Software"),
    }
    z.ab.is_some()
}

/// Dekodieren mit gegebener YUV-Lage: (Bild, Fehlercode, µs).
pub fn dekodieren_lage(d: &[u8], lage: [usize; 3]) -> (Option<Rgba>, i32, i64) {
    let mut z = Ziel { bild: None, lage };
    let t0 = crate::hw::now_us();
    // SAFETY: Puffer gültig während des Aufrufs; `fertig` schreibt in `z`.
    let r = unsafe { esp32os_jpeg_dekodieren(d.as_ptr(), d.len() as u32, false, (&raw mut z).cast(), fertig) };
    (if r == 0 { z.bild } else { None }, r, crate::hw::now_us() - t0)
}

/// Dekodieren mit Fehlercode (Nachweis/Messung).
pub fn dekodieren_mit_code(d: &[u8]) -> (Option<Rgba>, i32, i64) {
    dekodieren_lage(d, YUV_LAGE)
}

/// Haken für `kolibri::dekoder::jpeg_hw_setzen`.
pub fn dekodieren(d: &[u8]) -> Option<Rgba> {
    let (b, r, us) = dekodieren_mit_code(d);
    match &b {
        Some(b) => log::info!("JPEG HW: {}x{} in {:.1} ms", b.w, b.h, us as f32 / 1000.0),
        None if r == NICHT_UNTERSTUETZT || r == NICHT_GEFUNDEN => log::info!("JPEG HW: kein Baseline-JPEG (progressiv?) → Software"),
        None => log::warn!("JPEG HW: Fehler {r:#x} → Software"),
    }
    b
}
