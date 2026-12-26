//! Hardware-JPEG (P2) für `kolibri::dekoder`: JPEG-Einheit des ESP32-P4 über
//! `komponenten/esp32os/jpeg.c`. Die Einheit liefert YUV444 (bzw. grau); die
//! Umrechnung nach RGB (`kolibri::jpegraster`) hat den vollen JFIF-Bereich
//! (die DMA2D-Farbumrechnung rechnet mit TV-Bereich und übersättigt).
//! Progressive JPEGs kann die Einheit nicht (Treiber: nur Baseline) →
//! `None`, der Dekoder nimmt dann die Software.

use core::ffi::c_void;
use kolibri::dekoder::Rgba;
use kolibri::jpegraster::{Raster, YUV_LAGE, ycbcr};

unsafe extern "C" {
    fn esp32os_jpeg_dekodieren(
        daten: *const u8,
        laenge: u32,
        ziel: *mut c_void,
        fertig: extern "C" fn(*mut c_void, *const u8, u32, u32, u32, u32),
    ) -> i32;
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
    let [iy, iu, iv] = z.lage;
    for y in 0..h {
        let zeile = &quelle[(y * zb * bpp) as usize..((y * zb + w) * bpp) as usize];
        if bpp == 1 {
            v.extend(zeile.iter().map(|&g| 0xFF00_0000 | u32::from(g) * 0x01_0101));
        } else {
            v.extend(zeile.chunks_exact(3).map(|p| ycbcr(p[iy], p[iu], p[iv])));
        }
    }
    z.bild = Some(Rgba { w, h, px: v, delay: 0 });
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
    let r = unsafe { esp32os_jpeg_dekodieren(d.as_ptr(), d.len() as u32, (&raw mut z).cast(), raster_fertig) };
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
    let r = unsafe { esp32os_jpeg_dekodieren(d.as_ptr(), d.len() as u32, (&raw mut z).cast(), fertig) };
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
