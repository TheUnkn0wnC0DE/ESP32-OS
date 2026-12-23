//! Zeichenprimitive der KolibriOS-Systemfunktionen auf RGB565-Puffern:
//! Pixel (1), Rechteck (13), Linie (38), Bild (7), Palettenbild (65),
//! 32-Bit-Blit (73). Farben im KolibriOS-Format 0x00RRGGBB.

/// 0x00RRGGBB → RGB565.
#[inline]
pub fn zu565(c: u32) -> u16 {
    (((c >> 8) & 0xF800) | ((c >> 5) & 0x07E0) | ((c >> 3) & 0x001F)) as u16
}

/// RGB565 → 0x00RRGGBB (Bits aufgefüllt).
#[inline]
pub fn von565(p: u16) -> u32 {
    let r = u32::from(p >> 11) & 31;
    let g = u32::from(p >> 5) & 63;
    let b = u32::from(p) & 31;
    ((r << 3 | r >> 2) << 16) | ((g << 2 | g >> 4) << 8) | (b << 3 | b >> 2)
}

/// Bildpuffer RGB565, zeilenweise.
#[derive(Clone)]
pub struct Puffer {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u16>,
}

impl Puffer {
    pub fn neu(w: usize, h: usize, farbe: u32) -> Puffer {
        Puffer { w, h, px: vec![zu565(farbe); w * h] }
    }

    /// Wie [`Puffer::neu`] für Puffer, die ein Programm anfordert
    /// (Fenster): None, wenn der System-Heap dafür nicht reicht – mit
    /// [`RESERVE`] Luft für WLAN und Kern. Fehlerbericht 24.11.: Mit offenem
    /// Browser war der PSRAM knapp; das Startmenü forderte seinen
    /// Fensterpuffer an, die Belegung schlug fehl und brach die ganze
    /// Firmware ab (Neustart, „@menu“). Jetzt endet nur das Programm.
    pub fn versuche(w: usize, h: usize, farbe: u32, system_frei: usize) -> Option<Puffer> {
        let n = w.checked_mul(h)?;
        if n.checked_mul(2)?.checked_add(RESERVE)? > system_frei {
            return None;
        }
        let mut px = Vec::new();
        px.try_reserve_exact(n).ok()?;
        px.resize(n, zu565(farbe));
        Some(Puffer { w, h, px })
    }
}

/// Mindestens so viel System-Heap bleibt frei, wenn ein Programm einen
/// Puffer anfordert.
pub const RESERVE: usize = 256 * 1024;

/// Zusätzlich frei bleibender System-Heap, wenn ein gewöhnliches Programm
/// (nicht „@…“) einen Fensterpuffer anfordert: Platz für Startmenü,
/// Meldungen und Tastatur. Extremtest 6.12. (Guition, viele Programme
/// offen, dann ein grosses): die Programme nahmen den System-Heap bis auf
/// [`RESERVE`], danach bekam das Startmenü kein Fenster mehr („@menu:
/// Speicher voll“, 13-mal in 2 h) – der Nutzer konnte nichts mehr starten.
/// Gemessen am gesamten freien System-Heap, nicht am grössten Block:
/// Extremtest 7.12., nach den Speicher-Szenarien war der PSRAM zerstückelt
/// (2,7 MB frei, grösster Block 1,3 MB) – vom grössten Block abgezogen
/// blieb für den Dateimanager kein Fenster, der Nutzer konnte auch in Ruhe
/// nichts mehr öffnen.
pub const VORBEHALT_DIENSTE: usize = 768 * 1024;

/// Obergrenze für einen Fensterpuffer samt [`RESERVE`] (Wert für
/// [`Puffer::versuche`], der `Puffer + RESERVE ≤ Grenze` verlangt):
/// - Dienste (Startmenü, Meldung): der Puffer passt in den grössten freien
///   Block, und vom gesamten freien Heap bleibt danach [`RESERVE`].
///   Extremtest 7.12., Lauf 4: zerstückelter Heap (grösster Block 544 KB,
///   gesamt 1347 KB), das Menü (298 KB) verlangte Puffer plus Reserve am
///   Stück und bekam kein Fenster.
/// - gewöhnliche Programme: Puffer plus [`RESERVE`] am Stück, und vom
///   gesamten freien Heap bleibt danach [`VORBEHALT_DIENSTE`] (plus Reserve).
pub fn fenster_grenze(dienst: bool, groesster_block: usize, gesamt: usize) -> usize {
    if dienst {
        groesster_block.saturating_add(RESERVE).min(gesamt)
    } else {
        groesster_block.min(gesamt.saturating_sub(VORBEHALT_DIENSTE))
    }
}

/// PC-Tests: grösster freier Block des System-Heaps vortäuschen
/// (Plattform `PC`, `system_frei`); Standard unbegrenzt.
pub static TEST_SYSTEM_FREI: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(usize::MAX);

/// PC-Tests: gesamten freien System-Heap vortäuschen (zerstückelt: grösser
/// als [`TEST_SYSTEM_FREI`]); Standard: gleich [`TEST_SYSTEM_FREI`].
pub static TEST_SYSTEM_GESAMT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(usize::MAX);

/// PC-Tests: grösster Programmbereich, den die Plattform `PC` noch hergibt
/// (knapper Programm-Pool, X4); Standard unbegrenzt.
pub static TEST_BEREICH_MAX: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(usize::MAX);

/// Zeichenbereich in Pufferkoordinaten (Ende exklusiv).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Clip {
    pub fn schnitt(self, o: Clip) -> Clip {
        Clip { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) }
    }
    pub fn leer(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
}

/// Welche Umrechnung für Farben eines Programmfensters gilt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Farbwelt {
    /// Farben, wie sie sind (Dienste, neu gestaltete Programme, Browser)
    Echt,
    Hell,
    Dunkel,
    /// Stil „KolibriOS“ im dunklen Design (`dunkel`)
    AltDunkel,
}

/// Zeichnet in einen Puffer: Koordinaten relativ zum Ursprung (`ox`, `oy`),
/// beschnitten auf `clip`.
pub struct Zeichner<'a> {
    pub p: &'a mut Puffer,
    pub ox: i32,
    pub oy: i32,
    pub clip: Clip,
    /// Umrandung aller geschriebenen Pixel (Pufferkoordinaten, Dirty-Rect).
    pub beruehrt: Clip,
    /// Umrechnung der Farben für dieses Fenster ([`crate::thema`]).
    pub welt: Farbwelt,
    /// Bildschirmlage des Puffers (Z81: Glas zeigt, was dort darunter liegt).
    pub schirm: (i32, i32),
    /// Grund des Fensters, wenn es eine Titelleiste hat (Stil „KolibriOS“:
    /// jedes Programm hat seinen eigenen Grauton).
    pub grund: Option<u32>,
    /// Hier steht ein Bildlauf (die Liste ist länger als ihre Sicht): nach
    /// einem schnellen Wisch rollt sie aus ([`crate::sys::schwung`]).
    pub rollt: bool,
}

/// Leere Umrandung (für `beruehrt`).
pub const LEER: Clip = Clip { x0: i32::MAX, y0: i32::MAX, x1: i32::MIN, y1: i32::MIN };

impl Clip {
    /// Kleinstes Rechteck, das beide enthält (leere zählen nicht).
    pub fn vereinigung(self, o: Clip) -> Clip {
        if o.leer() {
            return self;
        }
        if self.leer() {
            return o;
        }
        Clip { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
    pub fn flaeche(self) -> i64 {
        if self.leer() { 0 } else { i64::from(self.x1 - self.x0) * i64::from(self.y1 - self.y0) }
    }
    pub fn verschoben(self, dx: i32, dy: i32) -> Clip {
        if self.leer() {
            return self;
        }
        Clip { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy }
    }
}

/// Invertier-Bit für Pixel/Linien (0x01xxxxxx).
pub const INVERT: u32 = 0x0100_0000;
/// Verlaufs-Bit für Rechtecke (0x80RRGGBB).
pub const VERLAUF: u32 = 0x8000_0000;

impl Zeichner<'_> {
    pub fn neu(p: &mut Puffer) -> Zeichner<'_> {
        let clip = Clip { x0: 0, y0: 0, x1: p.w as i32, y1: p.h as i32 };
        Zeichner { p, ox: 0, oy: 0, clip, beruehrt: LEER, welt: Farbwelt::Echt, schirm: (0, 0), grund: None, rollt: false }
    }

    /// Farbe eines Zeichenaufrufs, in die Farbwelt des Fensters umgerechnet.
    pub fn farbe(&self, c: u32) -> u32 {
        crate::thema::umrechnen(c, self.welt)
    }

    /// Textfarbe auf dem Grund bei `(x, y)` (Zeichenkoordinaten).
    pub fn textfarbe(&self, c: u32, x: i32, y: i32) -> u32 {
        crate::thema::textfarbe(c, self.lesen(x, y), self.welt)
    }

    /// Der ganze Puffer hat sich geändert (direkt beschrieben).
    pub fn alles_beruehrt(&mut self) {
        self.beruehrt = Clip { x0: 0, y0: 0, x1: self.p.w as i32, y1: self.p.h as i32 };
    }

    /// Rechteck (Koordinaten wie Zeichenaufrufe) als berührt merken.
    fn merke(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let r = self.sichtbar(x, y, w, h);
        self.beruehrt = self.beruehrt.vereinigung(r);
    }

    /// Sichtbarer Teil (Pufferkoordinaten) des Rechtecks `x, y, w, h` –
    /// ohne Überlauf auch bei Werten nahe `i32::MAX` aus C-Programmen.
    pub(crate) fn sichtbar(&self, x: i32, y: i32, w: i32, h: i32) -> Clip {
        let (x0, y0) = (x.saturating_add(self.ox), y.saturating_add(self.oy));
        Clip { x0, y0, x1: x0.saturating_add(w.max(0)), y1: y0.saturating_add(h.max(0)) }.schnitt(self.clip)
    }

    #[inline]
    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (x + self.ox, y + self.oy);
        (x >= self.clip.x0 && x < self.clip.x1 && y >= self.clip.y0 && y < self.clip.y1)
            .then(|| y as usize * self.p.w + x as usize)
    }

    /// Funktion 1: Pixel setzen (oder invertieren).
    pub fn pixel(&mut self, x: i32, y: i32, farbe: u32) {
        if let Some(i) = self.index(x, y) {
            self.p.px[i] = if farbe & INVERT != 0 { !self.p.px[i] } else { zu565(farbe) };
            self.merke(x, y, 1, 1);
        }
    }

    /// Pixel lesen (0x00RRGGBB), ausserhalb 0.
    pub fn lesen(&self, x: i32, y: i32) -> u32 {
        self.index(x, y).map_or(0, |i| von565(self.p.px[i]))
    }

    /// Gefülltes Rechteck, Farbe direkt in RGB565.
    pub fn fuellen565(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        let r = self.sichtbar(x, y, w, h);
        if r.leer() {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(r);
        for yy in r.y0..r.y1 {
            let a = yy as usize * self.p.w;
            self.p.px[a + r.x0 as usize..a + r.x1 as usize].fill(c);
        }
    }

    /// Funktion 13: Rechteck `w`×`h`; mit Verlaufs-Bit wird die Farbe je
    /// Zeile um 1 je Kanal dunkler (wie der KolibriOS-Kern).
    pub fn rechteck(&mut self, x: i32, y: i32, w: i32, h: i32, farbe: u32) {
        if farbe & VERLAUF == 0 {
            self.fuellen565(x, y, w, h, zu565(farbe));
            return;
        }
        let mut c = farbe & 0xFF_FFFF;
        for k in 0..h {
            self.fuellen565(x, y + k, w, 1, zu565(c));
            let ab = |v: u32| v.saturating_sub(1);
            c = (ab(c >> 16 & 0xFF) << 16) | (ab(c >> 8 & 0xFF) << 8) | ab(c & 0xFF);
        }
    }

    /// Funktion 38: Linie inklusive Endpunkt (Bresenham), Invertieren möglich.
    pub fn linie(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, farbe: u32) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut err) = (x0, y0, dx + dy);
        loop {
            self.pixel(x, y, farbe);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Funktion 65 (und 7 = 24 bpp, Zeilenabstand 0): Bild mit `bpp` Bit je
    /// Pixel, Palette für bpp ≤ 8, `zeilen_extra` Bytes nach jeder Zeile.
    #[allow(clippy::too_many_arguments)]
    pub fn bild(&mut self, data: &[u8], w: i32, h: i32, x: i32, y: i32, bpp: u32, palette: &[u32], zeilen_extra: i32) {
        // Sättigend: Auf 32 Bit wurde „4 · Breite“ sonst wieder klein und der
        // Griff in die Zeile unten lag ausserhalb (Absturz)
        let bytes = |n: usize| (w.max(0) as usize).saturating_mul(n);
        let schritt = match bpp {
            9 => bytes(1),
            15 | 16 => bytes(2),
            24 => bytes(3),
            32 => bytes(4),
            1 | 2 | 4 | 8 => bytes(bpp as usize).div_ceil(8),
            _ => return,
        };
        let pal = |i: usize| palette.get(i).copied().unwrap_or(0);
        self.merke(x, y, w, h);
        // 16 bpp ist schon das Format des Puffers (RGB565): einmal je Bild
        // beschneiden, dann ganze Zeilen übernehmen (B5: Browser scrollt
        // flüssig – vorher Umweg über 24 Bit und Prüfung je Bildpunkt)
        if bpp == 16 && zeilen_extra >= 0 {
            self.bild565(data, w, h, x, y, schritt.saturating_add(zeilen_extra as usize));
            return;
        }
        // Z19: nur der sichtbare Teil – vorher liefen die Schleifen über das
        // ganze Bild (bis 32767 × 32767 aus einem C-Programm, unter der
        // Weltsperre) und lasen jeden Bildpunkt vor der Clip-Prüfung
        let r = self.sichtbar(x, y, w, h);
        if r.leer() {
            return;
        }
        let (ya, ye) = (r.y0 - y.saturating_add(self.oy), r.y1 - y.saturating_add(self.oy));
        let (xa, xe) = (r.x0 - x.saturating_add(self.ox), r.x1 - x.saturating_add(self.ox));
        let abstand = schritt as i64 + i64::from(zeilen_extra);
        for yy in ya..ye {
            let Some(off) = i64::from(yy).checked_mul(abstand).and_then(|o| usize::try_from(o).ok()) else { continue };
            let z = match off.checked_add(schritt).and_then(|e| data.get(off..e)) {
                Some(z) => z,
                None => return,
            };
            // Farbbilder (Malen, C-Programme): die Zeile am Stück
            let n = bpp as usize / 8;
            if n >= 3 {
                let ziel = (r.y0 + yy - ya) as usize * self.p.w + r.x0 as usize;
                let quelle = z[xa as usize * n..xe as usize * n].chunks_exact(n);
                for (p, q) in self.p.px[ziel..].iter_mut().zip(quelle) {
                    *p = zu565(u32::from(q[2]) << 16 | u32::from(q[1]) << 8 | u32::from(q[0]));
                }
                continue;
            }
            for xx in xa..xe {
                let xu = xx as usize;
                let c = match bpp {
                    1 => pal(usize::from(z[xu / 8] >> (7 - xu % 8) & 1)),
                    2 => pal(usize::from(z[xu / 4] >> (6 - 2 * (xu % 4)) & 3)),
                    4 => pal(usize::from(z[xu / 2] >> (4 - 4 * (xu % 2)) & 15)),
                    8 => pal(usize::from(z[xu])),
                    9 => {
                        let g = u32::from(z[xu]);
                        g << 16 | g << 8 | g
                    }
                    15 => {
                        let v = u32::from(u16::from_le_bytes([z[2 * xu], z[2 * xu + 1]]));
                        let (r, g, b) = (v >> 10 & 31, v >> 5 & 31, v & 31);
                        (r << 3 | r >> 2) << 16 | (g << 3 | g >> 2) << 8 | (b << 3 | b >> 2)
                    }
                    _ => von565(u16::from_le_bytes([z[2 * xu], z[2 * xu + 1]])),
                };
                if let Some(i) = self.index(x + xx, y + yy) {
                    self.p.px[i] = zu565(c);
                }
            }
        }
    }

    /// Funktion 65 mit 16 bpp: RGB565 (Little Endian) zeilenweise in den
    /// Puffer, `abstand` Bytes von Zeile zu Zeile. Wie der allgemeine Weg:
    /// fehlt einer Zeile ein Teil der Daten, endet das Bild dort.
    fn bild565(&mut self, data: &[u8], w: i32, h: i32, x: i32, y: i32, abstand: usize) {
        let r = self.sichtbar(x, y, w, h);
        if r.leer() {
            return;
        }
        let zeile = 2 * w as usize;
        let links = 2 * (r.x0 - x.saturating_add(self.ox)) as usize;
        let n = (r.x1 - r.x0) as usize;
        for zy in r.y0..r.y1 {
            let Some(off) = ((zy - y.saturating_add(self.oy)) as usize).checked_mul(abstand) else { return };
            let Some(z) = off.checked_add(zeile).and_then(|e| data.get(off..e)) else { return };
            let a = zy as usize * self.p.w + r.x0 as usize;
            for (d, s) in self.p.px[a..a + n].iter_mut().zip(z[links..links + 2 * n].chunks_exact(2)) {
                *d = u16::from_le_bytes([s[0], s[1]]);
            }
        }
    }

    /// Funktion 73 (ROP 0 = Kopie): 32-bpp-Quelle (BGRX), Ziel- und
    /// Quellrechteck mit Beschnitt, `transparent`: Pixel mit Alpha 0 auslassen.
    #[allow(clippy::too_many_arguments)]
    pub fn blit32(
        &mut self,
        ziel: (i32, i32, i32, i32),
        quelle: (i32, i32, i32, i32),
        data: &[u8],
        zeile_bytes: usize,
        transparent: bool,
    ) {
        let (zx, zy, zw, zh) = ziel;
        let (qx, qy, qw, qh) = quelle;
        let w = zw.min(qw);
        let h = zh.min(qh);
        self.merke(zx, zy, w, h);
        // Z19: nur der sichtbare Teil des Ziels (vorher bis 2^62 Durchläufe
        // bei grossen Werten aus einem C-Programm, unter der Weltsperre)
        let r = self.sichtbar(zx, zy, w, h);
        if r.leer() {
            return;
        }
        let (ya, ye) = (r.y0 - zy.saturating_add(self.oy), r.y1 - zy.saturating_add(self.oy));
        let (xa, xe) = (r.x0 - zx.saturating_add(self.ox), r.x1 - zx.saturating_add(self.ox));
        for yy in ya..ye {
            let Some(sy) = qy.checked_add(yy).filter(|&s| s >= 0) else { continue };
            for xx in xa..xe {
                let Some(sx) = qx.checked_add(xx).filter(|&s| s >= 0) else { continue };
                // nicht über das Zeilenende in die nächste Zeile der Quelle
                if sx as usize >= zeile_bytes / 4 {
                    break;
                }
                let Some(o) = (sy as usize).checked_mul(zeile_bytes).and_then(|o| o.checked_add(sx as usize * 4)) else { continue };
                let Some(p) = o.checked_add(4).and_then(|e| data.get(o..e)) else { continue };
                if transparent && p[3] == 0 {
                    continue;
                }
                let c = u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0]);
                if let Some(i) = self.index(zx + xx, zy + yy) {
                    self.p.px[i] = zu565(c);
                }
            }
        }
    }

    /// Puffer `q` an (x, y) kopieren (Compositor).
    pub fn puffer(&mut self, q: &Puffer, x: i32, y: i32) {
        let r = Clip { x0: x + self.ox, y0: y + self.oy, x1: x + self.ox + q.w as i32, y1: y + self.oy + q.h as i32 }
            .schnitt(self.clip);
        if r.leer() {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(r);
        let qx0 = (r.x0 - x - self.ox) as usize;
        let n = (r.x1 - r.x0) as usize;
        for yy in r.y0..r.y1 {
            let qy = (yy - y - self.oy) as usize;
            let a = yy as usize * self.p.w + r.x0 as usize;
            let b = qy * q.w + qx0;
            self.p.px[a..a + n].copy_from_slice(&q.px[b..b + n]);
        }
    }
}

// ------------------------------------------- Z81: glatte Kanten, Schatten

/// Zwei RGB565-Farben mischen: `a` von 32 Teilen `f` über `u`.
#[inline]
pub fn mischen565(u: u16, f: u16, a: u32) -> u16 {
    let breit = |p: u16| (u32::from(p) | u32::from(p) << 16) & 0x07E0_F81F;
    let (u, f) = (breit(u), breit(f));
    let m = u.wrapping_add(f.wrapping_sub(u).wrapping_mul(a) >> 5) & 0x07E0_F81F;
    (m | m >> 16) as u16
}

/// Eine Zeile: `a` von 32 Teilen `quelle` über `ziel`. Z123: zwei Punkte in
/// einem Zug. Viertel kommen ohne Multiplikation aus (drei Mittelwerte statt
/// rund zwanzig Rechenschritten) und dürfen dafür um eine Farbstufe
/// abweichen; alles andere ist je Punkt genau [`mischen565`].
pub fn mischen_zeile(ziel: &mut [u16], quelle: &[u16], a: u32) {
    // Mittelwert je Farbanteil: das unterste Bit jedes Anteils fällt weg
    let mitte = |a: u32, b: u32| (a & b).wrapping_add(((a ^ b) & 0xF7DE_F7DE) >> 1);
    match a {
        0 => {}
        8 => zeile(ziel, quelle, |u, f| mitte(mitte(u, f), u)),
        16 => zeile(ziel, quelle, mitte),
        24 => zeile(ziel, quelle, |u, f| mitte(mitte(u, f), f)),
        32.. => {
            let n = ziel.len().min(quelle.len());
            ziel[..n].copy_from_slice(&quelle[..n]);
        }
        _ => zeile(ziel, quelle, |u, f| mischen_paar(u, f, a)),
    }
}

/// [`mischen565`] für zwei Punkte: Die sechs Farbanteile liegen abwechselnd in
/// zwei Hälften mit Platz für das Produkt.
#[inline(always)]
fn mischen_paar(u: u32, f: u32, a: u32) -> u32 {
    const M1: u32 = 0x07E0_F81F;
    const M2: u32 = 0xF81F_07E0;
    let (u1, f1) = (u & M1, f & M1);
    let (u2, f2) = ((u & M2) >> 5, (f & M2) >> 5);
    let m1 = u1.wrapping_add(f1.wrapping_sub(u1).wrapping_mul(a) >> 5) & M1;
    let m2 = (u2 << 5).wrapping_add(f2.wrapping_sub(u2).wrapping_mul(a)) & M2;
    m1 | m2
}

/// `paar(ziel, quelle)` auf je zwei Punkte zugleich anwenden, einzelne am Rand
/// doppelt belegt.
#[inline(always)]
fn zeile(ziel: &mut [u16], quelle: &[u16], paar: impl Fn(u32, u32) -> u32) {
    let n = ziel.len().min(quelle.len());
    let (ziel, quelle) = (&mut ziel[..n], &quelle[..n]);
    // SAFETY: Zwei u16 nebeneinander sind immer ein gültiges u32.
    let (kopf, mitte, ende) = unsafe { ziel.align_to_mut::<u32>() };
    let (qk, rest) = quelle.split_at(kopf.len());
    let (qm, qe) = rest.split_at(mitte.len() * 2);
    for (p, q) in kopf.iter_mut().zip(qk).chain(ende.iter_mut().zip(qe)) {
        *p = paar(u32::from(*p), u32::from(*q)) as u16;
    }
    // SAFETY: wie oben
    match unsafe { qm.align_to::<u32>() } {
        ([], q, []) => {
            for (p, q) in mitte.iter_mut().zip(q) {
                *p = paar(*p, *q);
            }
        }
        // die Quelle beginnt um einen Punkt versetzt
        _ => {
            for (p, q) in mitte.iter_mut().zip(qm.chunks_exact(2)) {
                *p = paar(*p, u32::from(q[0]) | u32::from(q[1]) << 16);
            }
        }
    }
}

/// Radien der vier Ecken: oben links, oben rechts, unten rechts, unten links.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Ecken {
    pub ol: i32,
    pub or: i32,
    pub ur: i32,
    pub ul: i32,
}

impl Ecken {
    pub const fn rund(r: i32) -> Ecken {
        Ecken { ol: r, or: r, ur: r, ul: r }
    }
    /// Federform, das Zeichen der Oberfläche: oben links und unten rechts
    /// gross, die beiden anderen Ecken klein.
    pub const fn feder(gross: i32, klein: i32) -> Ecken {
        Ecken { ol: gross, or: klein, ur: gross, ul: klein }
    }
    pub const fn oben(self) -> Ecken {
        Ecken { ur: 0, ul: 0, ..self }
    }
    pub fn kleiner(self, n: i32) -> Ecken {
        let k = |r: i32| (r - n).max(0);
        Ecken { ol: k(self.ol), or: k(self.or), ur: k(self.ur), ul: k(self.ul) }
    }
    pub fn max(self) -> i32 {
        self.ol.max(self.or).max(self.ur).max(self.ul)
    }
    /// So verkleinert, dass sich keine zwei Ecken einer Seite überschneiden.
    fn passend(self, w: i32, h: i32) -> Ecken {
        let teil = |a: i32, b: i32, n: i32| if a + b > n && a + b > 0 { n.max(0) as f32 / (a + b) as f32 } else { 1.0 };
        let f = teil(self.ol, self.or, w).min(teil(self.ul, self.ur, w)).min(teil(self.ol, self.ul, h)).min(teil(self.or, self.ur, h));
        if f >= 1.0 {
            return self;
        }
        let k = |r: i32| (r as f32 * f) as i32;
        Ecken { ol: k(self.ol), or: k(self.or), ur: k(self.ur), ul: k(self.ul) }
    }
}

/// Deckung (0–32) eines Bildpunkts in der Ecke eines runden Rechtecks:
/// `dx`, `dy` = Abstand des Punkts von den Kanten, `r` = Radius. Gerechnet
/// mit der Punktmitte gegen den Kreis, also eine Kante von einem Punkt
/// Breite.
#[inline]
pub fn eckendeckung(dx: i32, dy: i32, r: i32) -> u32 {
    if dx >= r || dy >= r {
        return 32;
    }
    let (x, y) = ((r - dx) as f32 - 0.5, (r - dy) as f32 - 0.5);
    let d = r as f32 + 0.5 - (x * x + y * y).sqrt();
    (d.clamp(0.0, 1.0) * 32.0 + 0.5) as u32
}

impl Zeichner<'_> {
    /// Fläche mit 4 Bit Deckung je Punkt einfärben (geglättete Schrift,
    /// einfarbige Symbole); Zeilen von `px` auf Byte gerundet.
    pub fn deckung(&mut self, x: i32, y: i32, b: i32, h: i32, px: &[u8], farbe: u16) {
        let r = self.sichtbar(x, y, b, h);
        if r.leer() {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(r);
        let zb = (b as usize).div_ceil(2);
        let (x0, y0) = (x + self.ox, y + self.oy);
        for yy in r.y0..r.y1 {
            let q = &px[(yy - y0) as usize * zb..][..zb];
            let a0 = yy as usize * self.p.w;
            for xx in r.x0..r.x1 {
                let i = (xx - x0) as usize;
                let a = u32::from(q[i / 2] >> (4 * (i & 1)) & 15);
                if a != 0 {
                    let p = &mut self.p.px[a0 + xx as usize];
                    *p = if a == 15 { farbe } else { mischen565(*p, farbe, (a * 32 + 7) / 15) };
                }
            }
        }
    }

    /// Bildpunkt zu `d`/32 behalten, den Rest aus `unten` (Z81, Fensterecken).
    pub fn mischen_px(&mut self, x: i32, y: i32, unten: u16, d: u32) {
        if let Some(i) = self.index(x, y) {
            self.p.px[i] = mischen565(unten, self.p.px[i], d);
        }
    }

    /// Bildpunkt setzen (Farbe schon in RGB565).
    pub fn setzen565(&mut self, x: i32, y: i32, c: u16) {
        if let Some(i) = self.index(x, y) {
            self.p.px[i] = c;
            self.merke(x, y, 1, 1);
        }
    }

    /// Bildpunkt mit `a`/32 Deckung über den Grund legen.
    pub fn mischen565_bei(&mut self, x: i32, y: i32, c: u16, a: u32) {
        if let Some(i) = self.index(x, y) {
            self.p.px[i] = if a >= 32 { c } else { mischen565(self.p.px[i], c, a) };
            self.merke(x, y, 1, 1);
        }
    }

    /// Rechteck mit `a`/32 Deckung über den Grund legen.
    pub fn schleier(&mut self, x: i32, y: i32, w: i32, h: i32, farbe: u32, a: u32) {
        let r = self.sichtbar(x, y, w, h);
        if r.leer() || a == 0 {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(r);
        let f = zu565(farbe);
        for yy in r.y0..r.y1 {
            let z = yy as usize * self.p.w;
            for p in &mut self.p.px[z + r.x0 as usize..z + r.x1 as usize] {
                *p = mischen565(*p, f, a.min(32));
            }
        }
    }

    /// Kasten mit runden Ecken: je Zeile eine Farbe (`farbe(zeile)`), Kanten
    /// geglättet, insgesamt `a`/32 deckend.
    #[allow(clippy::too_many_arguments)]
    pub fn rund_mit(&mut self, x: i32, y: i32, w: i32, h: i32, e: Ecken, a: u32, farbe: &dyn Fn(i32) -> u16) {
        let s = self.sichtbar(x, y, w, h);
        if s.leer() || a == 0 {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(s);
        let e = e.passend(w, h);
        let (x0, y0) = (x + self.ox, y + self.oy);
        for yy in s.y0..s.y1 {
            let v = yy - y0;
            let c = farbe(v);
            // Radius und Abstand zur Kante links und rechts in dieser Zeile
            let (rl, dl) = if v < e.ol { (e.ol, v) } else if h - 1 - v < e.ul { (e.ul, h - 1 - v) } else { (0, 0) };
            let (rr, dr) = if v < e.or { (e.or, v) } else if h - 1 - v < e.ur { (e.ur, h - 1 - v) } else { (0, 0) };
            let zeile = &mut self.p.px[yy as usize * self.p.w..][..self.p.w];
            // links gerundet, Mitte, rechts gerundet
            for xx in s.x0..(x0 + rl).min(s.x1) {
                let p = &mut zeile[xx as usize];
                *p = mischen565(*p, c, eckendeckung(xx - x0, dl, rl) * a.min(32) / 32);
            }
            let (m0, m1) = ((x0 + rl).max(s.x0), (x0 + w - rr).min(s.x1));
            if m1 > m0 {
                let mitte = &mut zeile[m0 as usize..m1 as usize];
                if a >= 32 {
                    mitte.fill(c);
                } else {
                    for p in mitte {
                        *p = mischen565(*p, c, a);
                    }
                }
            }
            for xx in (x0 + w - rr).max(s.x0)..s.x1 {
                let p = &mut zeile[xx as usize];
                *p = mischen565(*p, c, eckendeckung(x0 + w - 1 - xx, dr, rr) * a.min(32) / 32);
            }
        }
    }

    /// Kasten mit runden Ecken in einer Farbe.
    pub fn rund(&mut self, x: i32, y: i32, w: i32, h: i32, e: Ecken, farbe: u32) {
        let c = zu565(farbe);
        self.rund_mit(x, y, w, h, e, 32, &|_| c);
    }

    /// Kasten mit runden Ecken und 1 Punkt Rand.
    pub fn rund_rand(&mut self, x: i32, y: i32, w: i32, h: i32, e: Ecken, flaeche: u32, rand: u32) {
        self.rund(x, y, w, h, e, rand);
        self.rund(x + 1, y + 1, w - 2, h - 2, e.kleiner(1), flaeche);
    }

    /// Reihe ab (x, y) lesen; was nicht zu sehen ist, bleibt in `aus` stehen.
    pub fn zeile_lesen(&self, x: i32, y: i32, aus: &mut [u16]) {
        let s = self.sichtbar(x, y, aus.len() as i32, 1);
        if !s.leer() {
            let (ab, q) = ((s.x0 - self.ox - x) as usize, s.y0 as usize * self.p.w + s.x0 as usize);
            let n = (s.x1 - s.x0) as usize;
            aus[ab..ab + n].copy_from_slice(&self.p.px[q..q + n]);
        }
    }

    /// Reihe `px` ab (x, y) mit `a`/32 Deckung über das legen, was dort steht.
    pub fn zeile_mischen(&mut self, x: i32, y: i32, px: &[u16], a: u32) {
        let s = self.sichtbar(x, y, px.len() as i32, 1);
        if s.leer() || a == 0 {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(s);
        let (ab, ziel) = ((s.x0 - self.ox - x) as usize, s.y0 as usize * self.p.w + s.x0 as usize);
        let n = (s.x1 - s.x0) as usize;
        for (p, &c) in self.p.px[ziel..ziel + n].iter_mut().zip(&px[ab..ab + n]) {
            if *p != c {
                *p = mischen565(*p, c, a.min(32));
            }
        }
    }

    /// Reihe fertiger Bildpunkte ab (x, y).
    pub fn zeile565(&mut self, x: i32, y: i32, px: &[u16]) {
        let s = self.sichtbar(x, y, px.len() as i32, 1);
        if s.leer() {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(s);
        let ab = (s.x0 - self.ox - x) as usize;
        let ziel = s.y0 as usize * self.p.w + s.x0 as usize;
        let n = (s.x1 - s.x0) as usize;
        self.p.px[ziel..ziel + n].copy_from_slice(&px[ab..ab + n]);
    }

    /// Bild `px` (`w` breit) an (x, y), Ecken mit Radius `r` geglättet.
    pub fn bild_rund(&mut self, x: i32, y: i32, w: i32, px: &[u16], r: i32) {
        if w <= 0 {
            return;
        }
        let h = px.len() as i32 / w;
        for (j, zeile) in (0..h).zip(px.chunks_exact(w as usize)) {
            let dy = j.min(h - 1 - j);
            if dy >= r {
                self.zeile565(x, y + j, zeile);
                continue;
            }
            // zwischen den Ecken am Stück
            let ecke = r.min(w / 2);
            self.zeile565(x + ecke, y + j, &zeile[ecke as usize..(w - ecke) as usize]);
            for i in (0..ecke).chain(w - ecke..w) {
                self.mischen565_bei(x + i, y + j, zeile[i as usize], eckendeckung(i.min(w - 1 - i), dy, r));
            }
        }
    }

    /// Bild mit Alpha (0xAARRGGBB, `b` breit) über den Grund mischen.
    pub fn bild_alpha(&mut self, px: &[u32], b: i32, h: i32, x: i32, y: i32) {
        let r = self.sichtbar(x, y, b, h);
        if r.leer() || px.len() < (b * h) as usize {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(r);
        let (x0, y0) = (x + self.ox, y + self.oy);
        for yy in r.y0..r.y1 {
            let q = &px[((yy - y0) * b) as usize..][..b as usize];
            let ziel = &mut self.p.px[yy as usize * self.p.w..][..self.p.w];
            for xx in r.x0..r.x1 {
                let c = q[(xx - x0) as usize];
                match c >> 24 {
                    0 => {}
                    255 => ziel[xx as usize] = zu565(c),
                    a => {
                        // in voller Tiefe mischen: feine Kanten der Symbole
                        // (Rot und Blau zusammen; a auf 256 gestreckt)
                        let u = von565(ziel[xx as usize]);
                        let a = a + (a >> 7);
                        let rb = ((c & 0xFF_00FF) * a + (u & 0xFF_00FF) * (256 - a) + 0x80_0080) >> 8 & 0xFF_00FF;
                        let g = ((c & 0xFF00) * a + (u & 0xFF00) * (256 - a) + 0x8000) >> 8 & 0xFF00;
                        ziel[xx as usize] = zu565(rb | g);
                    }
                }
            }
        }
    }

    /// Strich mit runden Enden, geglättet; Koordinaten in Zehntelpunkten.
    pub fn strich(&mut self, von: (i32, i32), nach: (i32, i32), dicke: i32, farbe: u32) {
        let k = |v: i32| v as f32 / 10.0;
        let (x0, y0, x1, y1, r) = (k(von.0), k(von.1), k(nach.0), k(nach.1), k(dicke) / 2.0);
        let (ax, ay) = ((x0.min(x1) - r - 1.0).floor() as i32, (y0.min(y1) - r - 1.0).floor() as i32);
        let (bx, by) = ((x0.max(x1) + r + 1.0).ceil() as i32, (y0.max(y1) + r + 1.0).ceil() as i32);
        let s = self.sichtbar(ax, ay, bx - ax, by - ay);
        if s.leer() {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(s);
        let c = zu565(farbe);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let l2 = dx * dx + dy * dy;
        for yy in s.y0..s.y1 {
            for xx in s.x0..s.x1 {
                let (px, py) = ((xx - self.ox) as f32 + 0.5, (yy - self.oy) as f32 + 0.5);
                // Abstand zur Strecke
                let t = if l2 > 0.0 { (((px - x0) * dx + (py - y0) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let (ex, ey) = (px - x0 - t * dx, py - y0 - t * dy);
                let d = r + 0.5 - (ex * ex + ey * ey).sqrt();
                if d > 0.0 {
                    let p = &mut self.p.px[yy as usize * self.p.w + xx as usize];
                    *p = mischen565(*p, c, (d.min(1.0) * 32.0 + 0.5) as u32);
                }
            }
        }
    }

    /// Bogen mit runden Enden, geglättet: um `mitte` mit Radius `r` (Mitte
    /// des Strichs) und `dicke`, von `teil.0` bis `teil.1` (0 = oben, im
    /// Uhrzeigersinn, 1 = ganz herum), `deckung` von 256.
    pub fn bogen(&mut self, mitte: (f32, f32), r: f32, dicke: f32, teil: (f32, f32), farbe: u32, deckung: i32) {
        let aussen = r + dicke / 2.0 + 1.0;
        let (ax, ay) = ((mitte.0 - aussen).floor() as i32, (mitte.1 - aussen).floor() as i32);
        let g = (2.0 * aussen).ceil() as i32 + 1;
        let s = self.sichtbar(ax, ay, g, g);
        let weite = teil.1 - teil.0;
        if s.leer() || weite <= 0.0 {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(s);
        let c = zu565(farbe);
        let ende = |t: f32| {
            let (sin, cos) = (t * core::f32::consts::TAU).sin_cos();
            (r * sin, -r * cos)
        };
        let enden = [ende(teil.0), ende(teil.1)];
        let halb = dicke / 2.0 + 0.5;
        for yy in s.y0..s.y1 {
            for xx in s.x0..s.x1 {
                let (x, y) = ((xx - self.ox) as f32 + 0.5 - mitte.0, (yy - self.oy) as f32 + 0.5 - mitte.1);
                let mut d = halb - ((x * x + y * y).sqrt() - r).abs();
                if d <= 0.0 {
                    continue;
                }
                if weite < 1.0 && (x.atan2(-y) / core::f32::consts::TAU - teil.0).rem_euclid(1.0) > weite {
                    // neben dem Bogen: nur noch die runden Enden
                    let ab = |(ex, ey): (f32, f32)| ((x - ex) * (x - ex) + (y - ey) * (y - ey)).sqrt();
                    d = halb - ab(enden[0]).min(ab(enden[1]));
                    if d <= 0.0 {
                        continue;
                    }
                }
                let p = &mut self.p.px[yy as usize * self.p.w + xx as usize];
                *p = mischen565(*p, c, (d.min(1.0) * deckung as f32 / 8.0 + 0.5) as u32);
            }
        }
    }

    /// Kreis um die Mitte (`cx`, `cy`) in halben Punkten genau: `d` =
    /// Durchmesser.
    pub fn scheibe(&mut self, cx: i32, cy: i32, d: i32, farbe: u32) {
        self.rund(cx - d / 2, cy - d / 2, d, d, Ecken::rund(d / 2), farbe);
    }

    /// Weicher Schatten um den Kasten `x, y, w, h` (Radius `r`): `n` Punkte
    /// breit, innen `staerke`/32, nach aussen auslaufend. Der Kasten selbst
    /// bleibt frei; `versatz` schiebt den Schatten nach unten.
    pub fn schatten(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, n: i32, versatz: i32, staerke: u32) {
        let s = self.sichtbar(x - n, y - n + versatz, w + 2 * n, h + 2 * n);
        if s.leer() || n <= 0 {
            return;
        }
        self.beruehrt = self.beruehrt.vereinigung(s);
        let (x0, y0) = (x + self.ox, y + self.oy);
        // Deckung im Abstand `d` vom geraden Teil der Kante (r = Kante)
        let deckung = |d: f32| {
            let d = d - r as f32;
            if d >= n as f32 {
                return 0;
            }
            let t = 1.0 - d.max(0.0) / n as f32;
            (staerke as f32 * t * t + 0.5) as u32
        };
        // Der Compositor zeichnet den Schatten bei jedem Bild: gerechnet wird
        // nur in den Ecken, an den Kanten gilt ein Wert je Spalte bzw. Zeile
        let gerade: Vec<u32> = (0..=r + n).map(|d| deckung(d as f32)).collect();
        let bei = |d: i32| gerade.get(d.max(0) as usize).copied().unwrap_or(0);
        for yy in s.y0..s.y1 {
            // Abstand zur Kante des (verschobenen) Kastens, mit runden Ecken
            let v = yy - y0 - versatz;
            let ey = (r - v).max(v - (h - 1 - r)).max(0);
            let vv = yy - y0;
            let ziel = &mut self.p.px[yy as usize * self.p.w..][..self.p.w];
            // unter dem Kasten nichts: was darüber kommt, kann durchscheinen –
            // ausser in seinen runden Ecken
            let im_kasten = (0..h).contains(&vv);
            let eckzeile = im_kasten && vv.min(h - 1 - vv) < r;
            let frei = |u: i32| {
                let du = u.min(w - 1 - u);
                im_kasten && du >= 0 && !(eckzeile && du < r && eckendeckung(du, vv.min(h - 1 - vv), r) < 16)
            };
            // Spalten ohne Rundung: links und rechts davon einzeln
            let (m0, m1) = ((x0 + r).clamp(s.x0, s.x1), (x0 + w - r).clamp(s.x0, s.x1));
            let (m0, m1) = if m1 > m0 { (m0, m1) } else { (s.x1, s.x1) };
            for xx in (s.x0..m0).chain(m1..s.x1) {
                let u = xx - x0;
                if frei(u) {
                    continue;
                }
                let ex = (r - u).max(u - (w - 1 - r)).max(0);
                let a = if ex == 0 {
                    bei(ey)
                } else if ey == 0 {
                    bei(ex)
                } else {
                    deckung(((ex * ex + ey * ey) as f32).sqrt())
                };
                if a > 0 {
                    ziel[xx as usize] = mischen565(ziel[xx as usize], 0, a);
                }
            }
            let a = bei(ey);
            if m1 > m0 && !im_kasten && a > 0 {
                for p in &mut ziel[m0 as usize..m1 as usize] {
                    *p = mischen565(*p, 0, a);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Z123: Zwei Punkte in einem Zug ergeben genau dasselbe wie einzeln, bei
    /// jeder Deckung, Länge und Lage im Speicher; Viertel bis auf eine Stufe.
    #[test]
    fn zeile_mischt_wie_einzeln() {
        let mut z = 0x1234_5678u32;
        let mut wuerfel = || {
            z = z.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (z >> 13) as u16
        };
        let rand = [0, 0xFFFF, 0xF800, 0x07E0, 0x001F, 0x0821];
        let mut werte = |n: usize| (0..n).map(|i| if i % 5 == 0 { rand[wuerfel() as usize % 6] } else { wuerfel() }).collect::<Vec<u16>>();
        for a in 0..=32 {
            for (von, versatz, n) in [(0, 0, 64), (1, 1, 61), (0, 1, 62), (1, 0, 63), (2, 3, 1), (1, 2, 2), (0, 0, 0)] {
                let (alt, quelle) = (werte(80), werte(80));
                let mut neu = alt.clone();
                mischen_zeile(&mut neu[von..von + n], &quelle[versatz..versatz + n], a);
                for i in 0..80 {
                    let soll = if (von..von + n).contains(&i) { mischen565(alt[i], quelle[i - von + versatz], a) } else { alt[i] };
                    let teile = |c: u16| [c >> 11, c >> 5 & 63, c & 31].map(i32::from);
                    let ab = teile(neu[i]).iter().zip(teile(soll)).map(|(a, b)| (a - b).abs()).max().unwrap();
                    let darf = i32::from(matches!(a, 8 | 16 | 24));
                    assert!(ab <= darf, "a {a}, Stelle {i}, ab {von}/{versatz}, {n} Punkte: {:04X} statt {soll:04X}", neu[i]);
                }
            }
        }
    }

    /// Schatten Punkt für Punkt, wie er gemeint ist.
    impl Zeichner<'_> {
        #[allow(clippy::too_many_arguments)]
        fn schatten_genau(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, n: i32, versatz: i32, staerke: u32) {
            let s = self.sichtbar(x - n, y - n + versatz, w + 2 * n, h + 2 * n);
            if s.leer() || n <= 0 {
                return;
            }
            self.beruehrt = self.beruehrt.vereinigung(s);
            let (x0, y0) = (x + self.ox, y + self.oy);
            for yy in s.y0..s.y1 {
                // Abstand zur Kante des (verschobenen) Kastens, mit runden Ecken
                let v = yy - y0 - versatz;
                let ey = (r - v).max(v - (h - 1 - r)).max(0);
                let innen_y = (y0 + r..y0 + h - r).contains(&yy);
                let a0 = yy as usize * self.p.w;
                for xx in s.x0..s.x1 {
                    let u = xx - x0;
                    // unter dem Kasten nichts: was darüber kommt, kann
                    // durchscheinen
                    if (0..w).contains(&u) {
                        if innen_y {
                            continue;
                        }
                        let vv = yy - y0;
                        if (0..h).contains(&vv) && !(u.min(w - 1 - u) < r && vv.min(h - 1 - vv) < r && eckendeckung(u.min(w - 1 - u), vv.min(h - 1 - vv), r) < 16) {
                            continue;
                        }
                    }
                    let ex = (r - u).max(u - (w - 1 - r)).max(0);
                    let d = if ex == 0 { ey as f32 } else if ey == 0 { ex as f32 } else { ((ex * ex + ey * ey) as f32).sqrt() };
                    let d = d - r as f32;
                    if d >= n as f32 {
                        continue;
                    }
                    let t = 1.0 - d.max(0.0) / n as f32;
                    let a = (staerke as f32 * t * t + 0.5) as u32;
                    let p = &mut self.p.px[a0 + xx as usize];
                    *p = mischen565(*p, 0, a);
                }
            }
        }
    }

    #[test]
    fn schatten_wie_punkt_fuer_punkt() {
        for (x, y, w, h, r, n, v, a) in [(20, 16, 90, 50, 16, 18, 6, 12), (-10, 5, 60, 70, 20, 9, 3, 6), (40, 30, 20, 20, 10, 6, 3, 9), (3, 3, 150, 90, 8, 18, 6, 6), (100, 60, 48, 48, 12, 3, 1, 5)] {
            let (mut p, mut q) = (Puffer::neu(150, 110, 0xC0D0E0), Puffer::neu(150, 110, 0xC0D0E0));
            Zeichner::neu(&mut p).schatten(x, y, w, h, r, n, v, a);
            Zeichner::neu(&mut q).schatten_genau(x, y, w, h, r, n, v, a);
            let anders = p.px.iter().zip(&q.px).filter(|(a, b)| a != b).count();
            assert_eq!(anders, 0, "{x},{y} {w}x{h} r{r} n{n}");
        }
    }

    #[test]
    fn bild_16bpp_zeilen_beschnitten() {
        // 5×4-Bild mit 2 Byte Zeilen-Zusatz, teils ausserhalb (links, unten)
        // und mit Versatz des Arbeitsbereichs – Ergebnis wie je Bildpunkt
        let (w, h, extra) = (5i32, 4i32, 2usize);
        let mut data = Vec::new();
        for yy in 0..h {
            for xx in 0..w {
                data.extend_from_slice(&(0x1234u16.wrapping_mul((yy * 7 + xx + 1) as u16)).to_le_bytes());
            }
            data.extend_from_slice(&[0xEE; 2]);
        }
        let mut p = Puffer::neu(8, 6, 0);
        let mut z = Zeichner::neu(&mut p);
        z.ox = 1;
        z.oy = 1;
        z.clip = Clip { x0: 1, y0: 1, x1: 8, y1: 4 };
        z.bild(&data, w, h, -2, 1, 16, &[], extra as i32);
        let beruehrt = z.beruehrt;
        for py in 0..6i32 {
            for px in 0..8i32 {
                let (bx, by) = (px - 1 + 2, py - 1 - 1);
                let innen = (1..8).contains(&px) && (1..4).contains(&py) && (0..w).contains(&bx) && (0..h).contains(&by);
                let soll = if innen {
                    let o = by as usize * (2 * w as usize + extra) + 2 * bx as usize;
                    u16::from_le_bytes([data[o], data[o + 1]])
                } else {
                    zu565(0)
                };
                assert_eq!(p.px[py as usize * 8 + px as usize], soll, "Bildpunkt {px},{py}");
            }
        }
        assert_eq!(beruehrt, Clip { x0: 1, y0: 2, x1: 4, y1: 4 });
        // 24 und 32 bpp: dieselbe Lage und derselbe Beschnitt
        for n in [3usize, 4] {
            let data: Vec<u8> = (0..h as usize * (w as usize * n + extra)).map(|i| (i * 37 + 11) as u8).collect();
            let mut p = Puffer::neu(8, 6, 0);
            let mut z = Zeichner::neu(&mut p);
            (z.ox, z.oy) = (1, 1);
            z.clip = Clip { x0: 1, y0: 1, x1: 8, y1: 4 };
            z.bild(&data, w, h, -2, 1, 8 * n as u32, &[], extra as i32);
            assert_eq!(z.beruehrt, beruehrt);
            for py in 0..6i32 {
                for px in 0..8i32 {
                    let (bx, by) = (px - 1 + 2, py - 1 - 1);
                    let innen = (1..8).contains(&px) && (1..4).contains(&py) && (0..w).contains(&bx) && (0..h).contains(&by);
                    let o = if innen { by as usize * (w as usize * n + extra) + n * bx as usize } else { 0 };
                    let soll = if innen { u32::from(data[o + 2]) << 16 | u32::from(data[o + 1]) << 8 | u32::from(data[o]) } else { 0 };
                    assert_eq!(p.px[py as usize * 8 + px as usize], zu565(soll), "{n} Byte: Bildpunkt {px},{py}");
                }
            }
        }
        // zu wenig Daten: endet an der ersten unvollständigen Zeile
        let mut p = Puffer::neu(4, 4, 0);
        let mut z = Zeichner::neu(&mut p);
        z.bild(&[0xFF; 2 * 4 + 3], 4, 2, 0, 0, 16, &[], 0);
        assert_eq!(&p.px[..4], &[0xFFFF; 4]);
        assert_eq!(&p.px[4..8], &[0; 4]);
    }

    /// Z19: riesige Masse aus einem C-Programm (Funktion 65/73) – nur der
    /// sichtbare Teil wird gelesen und gezeichnet, kein Überlauf, schnell.
    #[test]
    fn riesige_masse_nur_sichtbarer_teil() {
        let t = std::time::Instant::now();
        let mut p = Puffer::neu(8, 4, 0);
        let mut z = Zeichner::neu(&mut p);
        // 32-bpp-Quelle 2×2 (weiss), Ziel und Quelle „0x7FFFFFFF“ gross
        let q = [0xFFu8; 16];
        z.blit32((1, 1, i32::MAX, i32::MAX), (0, 0, i32::MAX, i32::MAX), &q, 8, false);
        assert_eq!((z.lesen(1, 1), z.lesen(2, 2), z.lesen(3, 1)), (0xFFFFFF, 0xFFFFFF, 0), "nur die 2×2 Daten");
        // Ziel am Rand von i32
        z.blit32((i32::MAX - 1, i32::MAX - 1, i32::MAX, i32::MAX), (0, 0, 2, 2), &q, 8, false);
        z.blit32((-5, -5, 10, 10), (i32::MAX - 3, i32::MAX - 3, 10, 10), &q, 8, false);
        // Bild 32767 × 32767 mit 24 bpp, aber nur 4 Zeilen à 3 Byte Daten
        let mut p = Puffer::neu(8, 4, 0);
        let mut z = Zeichner::neu(&mut p);
        z.bild(&[0xFF; 3 * 32767 * 2], 32767, 32767, 0, 0, 24, &[], 0);
        assert_eq!((z.lesen(7, 1), z.lesen(0, 2)), (0xFFFFFF, 0), "zwei volle Zeilen, dann Ende");
        z.bild(&[0xFF; 16], i32::MAX, i32::MAX, i32::MAX - 1, 0, 32, &[], 0);
        z.bild(&[0xFF; 16], 4, 4, 0, 0, 16, &[], i32::MIN);
        // 32 Bit: Breite mal Bytes je Bildpunkt lief über und wurde klein,
        // der Griff in die Zeile ging daneben
        z.bild(&[0xFF; 64], 0x4000_0001, 2, 0, 0, 32, &[], 0);
        z.bild(&[0xFF; 64], 0x5555_5556, 2, 0, 0, 24, &[], 0);
        z.bild(&[0xFF; 64], i32::MAX, 2, 0, 0, 16, &[], i32::MAX);
        assert!(t.elapsed() < std::time::Duration::from_secs(1), "{:?}", t.elapsed());
    }

    #[test]
    fn farben_hin_und_zurueck() {
        for c in [0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF] {
            assert_eq!(von565(zu565(c)), c);
        }
    }

    #[test]
    fn linie_mit_endpunkt_und_clip() {
        let mut p = Puffer::neu(10, 10, 0);
        let mut z = Zeichner::neu(&mut p);
        z.linie(0, 0, 9, 9, 0xFFFFFF);
        z.linie(-5, 2, 20, 2, 0xFF0000);
        assert_eq!(z.lesen(9, 9), 0xFFFFFF);
        assert_eq!(z.lesen(0, 2), 0xFF0000);
        assert_eq!(z.lesen(9, 2), 0xFF0000);
        assert_eq!(z.lesen(3, 4), 0);
    }

    #[test]
    fn palettenbild_1bit_msb_zuerst() {
        let mut p = Puffer::neu(8, 1, 0);
        let mut z = Zeichner::neu(&mut p);
        z.bild(&[0b1000_0001], 8, 1, 0, 0, 1, &[0x000000, 0xFFFFFF], 0);
        assert_eq!(z.lesen(0, 0), 0xFFFFFF);
        assert_eq!(z.lesen(1, 0), 0);
        assert_eq!(z.lesen(7, 0), 0xFFFFFF);
    }
}
