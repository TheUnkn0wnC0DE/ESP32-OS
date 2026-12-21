//! A4: Kalender (Auftrag Abschnitt 5) – Monatsansicht, Woche ab Montag,
//! heute hervorgehoben, Wochenende grau. Monat wechseln: nach links/oben
//! wischen = nächster Monat, nach rechts/unten = voriger (ein Wechsel je
//! Wischbewegung), oder die Knöpfe „<“ und „>“; der Monatsname springt
//! zurück auf heute. Links steht die Kalenderwoche (ISO 8601: Woche ab
//! Montag, Woche 1 enthält den ersten Donnerstag des Jahres).
//!
//! Z60: Termine. Tage mit Terminen tragen einen Punkt; ein Tipp auf einen
//! Tag zeigt seine Termine (Zeit, Titel, Erinnerung), „+“ legt einen an
//! (Titel, Uhrzeit, Erinnerung keine/zur Zeit/15 min/1 h/1 Tag vorher),
//! „X“ löscht nach einem zweiten Tipp. Die Erinnerung meldet die
//! Taskleiste (`termine::pruefen`).

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use crate::termine::Termin;
use kern::sys;

// Fenster (Arbeitsbereich-Koordinaten)
pub const FX: i32 = 120;
pub const FY: i32 = 4;
pub const FW: i32 = 400;
pub const FH: i32 = 306;
const IW: i32 = FW - 10;

pub const K_ZURUECK: u32 = 2;
pub const K_VOR: u32 = 3;
pub const K_HEUTE: u32 = 4;
/// Tagesansicht: zurück zum Monat, neuer Termin, Löschen (40 + Zeile)
pub const K_MONAT: u32 = 5;
pub const K_NEU: u32 = 6;
pub const K_LOESCHEN: u32 = 40;
/// Tage im Monat: 100 + Tag
pub const K_TAG: u32 = 100;
/// Terminzeilen der Tagesansicht
const ZEILE_Y: i32 = 50;
const ZEILE_H: i32 = 36;
pub const ZEILEN: usize = 5;

/// Kopfzeile, Wochentage, Raster (6 Wochen × 7 Tage)
const KOPF_Y: i32 = 6;
const KOPF_H: i32 = 36;
const TAGE_Y: i32 = 48;
/// Spalte der Kalenderwochen links vom Raster
const KW_X: i32 = 4;
const KW_W: i32 = 36;
pub const RASTER_X: i32 = 44;
pub const RASTER_Y: i32 = 70;
pub const ZELLE_W: i32 = 48;
pub const ZELLE_H: i32 = 30;

/// Angezeigter Monat (Jahr · 12 + Monat − 1) – für Tests und das Board-Log.
static ANGEZEIGT: AtomicU32 = AtomicU32::new(0);
/// Offener Tag (0 = Monatsansicht) – für Tests.
static TAG_OFFEN: AtomicU32 = AtomicU32::new(0);

/// Offener Tag der Tagesansicht (0 = Monat).
pub fn tag_zuletzt() -> u32 {
    TAG_OFFEN.load(Relaxed)
}

/// Zuletzt angezeigter Monat (Jahr, Monat 1..=12); (0, 0) vor dem ersten Bild.
pub fn monat_zuletzt() -> (i64, u32) {
    let a = ANGEZEIGT.load(Relaxed);
    if a == 0 { (0, 0) } else { (i64::from(a / 12), a % 12 + 1) }
}

/// Lage eines Knopfs (x, y, Breite, Höhe; Arbeitsbereich).
pub fn knopf_lage(k: u32) -> (i32, i32, i32, i32) {
    match k {
        K_ZURUECK => (6, KOPF_Y, 64, KOPF_H),
        K_VOR => (IW - 70, KOPF_Y, 64, KOPF_H),
        K_HEUTE => (76, KOPF_Y, IW - 152, KOPF_H),
        K_MONAT => (6, KOPF_Y, 64, KOPF_H),
        K_NEU => (IW - 70, KOPF_Y, 64, KOPF_H),
        k if (K_LOESCHEN..K_LOESCHEN + ZEILEN as u32).contains(&k) => (IW - 52, ZEILE_Y + (k - K_LOESCHEN) as i32 * ZEILE_H + 2, 46, ZEILE_H - 4),
        k if k > K_TAG && k <= K_TAG + 31 => {
            // Zelle des Tages im angezeigten Monat
            let (j, m) = monat_zuletzt();
            if m == 0 {
                return (0, 0, 0, 0);
            }
            let p = erster_spalte(j, m) as i32 + (k - K_TAG) as i32 - 1;
            (RASTER_X + p % 7 * ZELLE_W, RASTER_Y + p / 7 * ZELLE_H, ZELLE_W, ZELLE_H)
        }
        _ => (0, 0, 0, 0),
    }
}

/// Mitte eines Knopfs (Arbeitsbereich) – für Tests und den Autopiloten.
pub fn knopf_mitte(k: u32) -> (i32, i32) {
    let (x, y, w, h) = knopf_lage(k);
    (x + w / 2, y + h / 2)
}

pub(crate) const MONATE: [(&str, &str); 12] = [
    ("January", "Januar"),
    ("February", "Februar"),
    ("March", "März"),
    ("April", "April"),
    ("May", "Mai"),
    ("June", "Juni"),
    ("July", "Juli"),
    ("August", "August"),
    ("September", "September"),
    ("October", "Oktober"),
    ("November", "November"),
    ("December", "Dezember"),
];

const WOCHENTAGE: [(&str, &str); 7] = [("Mo", "Mo"), ("Tu", "Di"), ("We", "Mi"), ("Th", "Do"), ("Fr", "Fr"), ("Sa", "Sa"), ("Su", "So")];

/// Tage im Monat.
pub fn tage_im_monat(j: i64, m: u32) -> u32 {
    let (nj, nm) = if m == 12 { (j + 1, 1) } else { (j, m + 1) };
    (kern::zeit::tage_aus_datum(nj, nm, 1) - kern::zeit::tage_aus_datum(j, m, 1)) as u32
}

/// Spalte des Ersten (0 = Montag).
pub fn erster_spalte(j: i64, m: u32) -> u32 {
    (kern::zeit::wochentag(kern::zeit::tage_aus_datum(j, m, 1)) + 6) % 7
}

/// Kalenderwoche nach ISO 8601 des Tages `tage` (Tage seit 1970).
pub fn kalenderwoche(tage: i64) -> u32 {
    // Donnerstag derselben Woche bestimmt das Jahr der Woche
    let donnerstag = tage - i64::from((kern::zeit::wochentag(tage) + 6) % 7) + 3;
    let (j, _, _) = kern::zeit::datum_aus_tagen(donnerstag);
    ((donnerstag - kern::zeit::tage_aus_datum(j, 1, 1)) / 7 + 1) as u32
}

/// Monat verschieben.
fn verschieben(j: i64, m: u32, d: i32) -> (i64, u32) {
    let i = j * 12 + i64::from(m) - 1 + i64::from(d);
    (i.div_euclid(12), i.rem_euclid(12) as u32 + 1)
}

/// Heute (lokal); vor dem Stellen der Uhr: None.
fn heute() -> Option<(i64, u32, u32)> {
    let t = kern::zeit::unix();
    (t >= crate::konfig::UHR_GUELTIG_AB).then(|| kern::zeit::datum_aus_tagen(kern::zeit::lokal(t).div_euclid(86_400)))
}

fn text(x: i32, y: i32, s: &str, farbe: u32, mal: u32) {
    let f = 0x3000_0000 | (mal.clamp(1, 8) - 1) << 24;
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, f | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn text_mittig(x: i32, w: i32, y: i32, s: &str, farbe: u32, mal: u32) {
    let breite = s.chars().count() as i32 * 8 * mal as i32;
    text(x + (w - breite) / 2, y, s, farbe, mal);
}

fn knopf(k: u32, beschriftung: &str, farbe: u32) {
    let (x, y, w, h) = knopf_lage(k);
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, k, farbe);
    text_mittig(x, w, y + (h - 32) / 2, beschriftung, 0x202020, 2);
}

fn zeichnen(j: i64, m: u32, termine: &[Termin]) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xF4F4F4, 0, Some(kern::sprache::t("Calendar", "Kalender")));
    knopf(K_ZURUECK, "<", 0xC9D6EA);
    knopf(K_VOR, ">", 0xC9D6EA);
    let (en, de) = MONATE[(m - 1) as usize];
    knopf(K_HEUTE, &format!("{} {j}", kern::sprache::t(en, de)), 0xF4F4F4);
    for (i, (en, de)) in WOCHENTAGE.iter().enumerate() {
        let farbe = if i >= 5 { 0x909090 } else { 0x404040 };
        text_mittig(RASTER_X + i as i32 * ZELLE_W, ZELLE_W, TAGE_Y, kern::sprache::t(en, de), farbe, 1);
    }
    let heute = heute();
    let erster = erster_spalte(j, m) as i32;
    // Kalenderwochen: Kopf und je Zeile die Woche ihres Montags
    text_mittig(KW_X, KW_W, TAGE_Y, kern::sprache::t("Wk", "KW"), 0x7A8AA6, 1);
    let tag1 = kern::zeit::tage_aus_datum(j, m, 1);
    let zeilen = (erster + tage_im_monat(j, m) as i32 - 1) / 7 + 1;
    for ze in 0..zeilen {
        let montag = tag1 - i64::from(erster) + i64::from(ze) * 7;
        let y = RASTER_Y + ze * ZELLE_H;
        sys::rechteck(((KW_X + 2) as u32) << 16 | (KW_W - 4) as u32, ((y + 3) as u32) << 16 | (ZELLE_H - 6) as u32, 0xE4E9F2);
        text_mittig(KW_X, KW_W, y + (ZELLE_H - 16) / 2, &kalenderwoche(montag).to_string(), 0x5A6A86, 1);
    }
    for d in 1..=tage_im_monat(j, m) as i32 {
        let p = erster + d - 1;
        let (sp, ze) = (p % 7, p / 7);
        let (x, y) = (RASTER_X + sp * ZELLE_W, RASTER_Y + ze * ZELLE_H);
        // Z60: Tag antippen öffnet seine Termine (unsichtbarer Knopf)
        sys::knopf((x as u32) << 16 | (ZELLE_W - 1) as u32, (y as u32) << 16 | (ZELLE_H - 1) as u32, 0x4000_0000 | (K_TAG + d as u32), 0);
        let ist_heute = heute == Some((j, m, d as u32));
        if ist_heute {
            sys::rechteck(((x + 6) as u32) << 16 | (ZELLE_W - 12) as u32, ((y + 1) as u32) << 16 | (ZELLE_H - 2) as u32, 0x3A7BD5);
        }
        let farbe = if ist_heute {
            0xFFFFFF
        } else if sp >= 5 {
            0x909090
        } else {
            0x101010
        };
        text_mittig(x, ZELLE_W, y + (ZELLE_H - 16) / 2, &d.to_string(), farbe, 1);
        // Punkt unter Tagen mit Terminen
        let tag = kern::zeit::tage_aus_datum(j, m, d as u32);
        if termine.iter().any(|t| t.tag == tag) {
            let pf = if ist_heute { 0xFFFFFF } else { 0xD0502A };
            sys::rechteck(((x + ZELLE_W / 2 - 4) as u32) << 16 | 8, ((y + ZELLE_H - 6) as u32) << 16 | 3, pf);
        }
    }
    sys::neuzeichnen(2);
    TAG_OFFEN.store(0, Relaxed);
    ANGEZEIGT.store((j * 12 + i64::from(m) - 1) as u32, Relaxed);
    sys::debug_text(&format!("Kalender: {} {j}", kern::sprache::t(en, de)));
}

/// Termine eines Tages (sortiert nach Zeit) mit ihrem Index in `alle`.
fn am_tag(alle: &[Termin], tag: i64) -> Vec<(usize, &Termin)> {
    alle.iter().enumerate().filter(|(_, t)| t.tag == tag).collect()
}

struct Tag {
    d: u32,
    oben: usize,
    loeschen: Option<usize>,
    meldung: Option<(String, u32)>,
}

fn zeichnen_tag(j: i64, m: u32, tag: &Tag, termine: &[Termin]) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xF4F4F4, 0, Some(kern::sprache::t("Calendar", "Kalender")));
    let tage = kern::zeit::tage_aus_datum(j, m, tag.d);
    let wt = WOCHENTAGE[(tage + 3).rem_euclid(7) as usize];
    knopf(K_MONAT, "<", 0xC9D6EA);
    {
        let (x, y, w, h) = knopf_lage(K_NEU);
        sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, K_NEU, 0x2E9E6F);
        text_mittig(x, w, y + (h - 32) / 2, "+", 0xFFFFFF, 2);
    }
    text_mittig(76, IW - 152, KOPF_Y + 10, &format!("{} {:02}.{m:02}.{j}", kern::sprache::t(wt.0, wt.1), tag.d), 0x202020, 1);
    let liste = am_tag(termine, tage);
    if liste.is_empty() {
        text(12, ZEILE_Y + 10, kern::sprache::t("No appointments.", "Keine Termine."), 0x505050, 1);
        text(12, ZEILE_Y + 30, kern::sprache::t("Add one with +.", "Mit + einen anlegen."), 0x505050, 1);
    }
    for (k, (_, termin)) in liste.iter().skip(tag.oben).take(ZEILEN).enumerate() {
        let y = ZEILE_Y + k as i32 * ZEILE_H;
        sys::rechteck(4 << 16 | (IW - 8) as u32, ((y + 1) as u32) << 16 | (ZEILE_H - 2) as u32, if k % 2 == 0 { 0xFFFFFF } else { 0xECEFF4 });
        text(10, y + 2, &termin.zeit_text(), 0x1A4A8A, 1);
        let titel: String = termin.titel.chars().take(((IW - 64 - 60) / 8) as usize).collect();
        text(64, y + 2, &titel, 0x101010, 1);
        let erinnerung = if termin.vorher.is_some() { crate::termine::vorlauf_text(termin.vorher) } else { "" };
        text(64, y + 18, erinnerung, 0x707A88, 1);
        let sicher = tag.loeschen == Some(tag.oben + k);
        let id = K_LOESCHEN + k as u32;
        let (x, yy, w, h) = knopf_lage(id);
        sys::knopf((x as u32) << 16 | (w - 1) as u32, (yy as u32) << 16 | (h - 1) as u32, id, if sicher { 0xC04040 } else { 0xD8DDE4 });
        text_mittig(x, w, yy + (h - 16) / 2, if sicher { "?" } else { "X" }, if sicher { 0xFFFFFF } else { 0x404040 }, 1);
    }
    if liste.len() > tag.oben + ZEILEN {
        text(IW - 120, ZEILE_Y + ZEILEN as i32 * ZEILE_H - 2, kern::sprache::t("more ...", "weitere ..."), 0x707A88, 1);
    }
    if let Some((s, f)) = &tag.meldung {
        text(10, ZEILE_Y + ZEILEN as i32 * ZEILE_H + 2, s, *f, 1);
    }
    sys::neuzeichnen(2);
    TAG_OFFEN.store(tag.d, Relaxed);
}

/// Neuer Termin am Tag `tage`: Titel, Uhrzeit, Erinnerung.
fn neuer_termin(termine: &mut Vec<Termin>, tage: i64, tag: &mut Tag) {
    use kern::sprache::t;
    let Some(titel) = crate::dateimanager::name_dialog(t("New appointment", "Neuer Termin"), "") else { return };
    let Some(zeit) = crate::dateimanager::name_dialog(t("Time (e.g. 14:30)", "Uhrzeit (z. B. 14:30)"), "") else { return };
    let Some(minute) = crate::termine::zeit_lesen(&zeit) else {
        tag.meldung = Some((t("Invalid time", "Ungültige Uhrzeit").into(), 0xB03030));
        return;
    };
    let namen: Vec<&str> = crate::termine::VORLAEUFE.iter().map(|v| crate::termine::vorlauf_text(*v)).collect();
    let (x, y, _, _) = knopf_lage(K_NEU);
    let skin = sys::stil(4, 0, 0, &mut []).0 as i32;
    let wahl = kolibri::dialog::kontextmenue(FX + 5 + x - 120, FY + skin + y, &namen);
    let vorher = wahl.and_then(|i| crate::termine::VORLAEUFE.get(i).copied()).flatten();
    if termine.len() >= crate::termine::MAX {
        tag.meldung = Some((t("Too many appointments", "Zu viele Termine").into(), 0xB03030));
        return;
    }
    termine.push(Termin { tag: tage, minute, vorher, titel: titel.replace(['\n', '\r'], " ") });
    termine.sort_by_key(|t| (t.tag, t.minute));
    tag.meldung = Some(if crate::termine::speichern(termine) {
        (format!("{} {:02}:{:02}", t("Saved:", "Gespeichert:"), minute / 60, minute % 60), 0x206030)
    } else {
        (t("Could not save", "Speichern fehlgeschlagen").into(), 0xB03030)
    });
    sys::debug_text(&format!("Kalender: Termin {:02}:{:02} {titel} ({vorher:?})", minute / 60, minute % 60));
}

/// Programm „kalender“.
pub fn programm() {
    // Ereignisse: Neuzeichnen, Tasten, Knöpfe, Maus (Wischen = Scrollen)
    sys::maske(0x27);
    let (mut j, mut m) = heute().map_or((2026, 1), |(j, m, _)| (j, m));
    let mut termine = crate::termine::alle();
    let mut tag: Option<Tag> = None;
    // Wischen: Summe der Scrollschritte einer Bewegung, ein Wechsel je Bewegung
    let (mut wisch, mut wisch_t, mut fertig) = (0i32, 0u32, false);
    loop {
        let mut neu = None;
        let mut neu_zeichnen = false;
        match sys::warte_ereignis() {
            1 => neu_zeichnen = true,
            2 => {
                // Pfeiltasten/Bild auf/ab wechseln den Monat
                loop {
                    let c = sys::taste();
                    if c & 0xFF == 1 {
                        break;
                    }
                    match (c >> 8) & 0xFF {
                        // Escape: aus dem Tag zurück
                        27 if tag.is_some() => {
                            tag = None;
                            neu_zeichnen = true;
                        }
                        // links, oben, Bild auf
                        176 | 178 | 184 if tag.is_none() => neu = Some(verschieben(j, m, -1)),
                        // rechts, unten, Bild ab
                        179 | 177 | 183 if tag.is_none() => neu = Some(verschieben(j, m, 1)),
                        _ => {}
                    }
                }
            }
            3 => {
                let id = sys::knopf_id() >> 8;
                let loeschen_vorher = tag.as_mut().and_then(|t| t.loeschen.take());
                match (id, tag.as_mut()) {
                    (1, _) => return,
                    (K_MONAT, Some(_)) => tag = None,
                    (K_NEU, Some(t)) => {
                        neuer_termin(&mut termine, kern::zeit::tage_aus_datum(j, m, t.d), t);
                        termine = crate::termine::alle();
                    }
                    (k, Some(t)) if (K_LOESCHEN..K_LOESCHEN + ZEILEN as u32).contains(&k) => {
                        let zeile = t.oben + (k - K_LOESCHEN) as usize;
                        let tage = kern::zeit::tage_aus_datum(j, m, t.d);
                        if loeschen_vorher == Some(zeile) {
                            if let Some(&(i, _)) = am_tag(&termine, tage).get(zeile) {
                                let weg = termine.remove(i);
                                crate::termine::speichern(&termine);
                                t.meldung = Some((format!("{} {}", kern::sprache::t("Deleted:", "Gelöscht:"), weg.titel), 0x505050));
                                t.oben = t.oben.min(am_tag(&termine, tage).len().saturating_sub(ZEILEN));
                            }
                        } else {
                            t.loeschen = Some(zeile);
                            t.meldung = None;
                        }
                    }
                    (K_ZURUECK, None) => neu = Some(verschieben(j, m, -1)),
                    (K_VOR, None) => neu = Some(verschieben(j, m, 1)),
                    (K_HEUTE, None) => neu = heute().map(|(j, m, _)| (j, m)),
                    (k, None) if k > K_TAG && k <= K_TAG + tage_im_monat(j, m) => {
                        tag = Some(Tag { d: k - K_TAG, oben: 0, loeschen: None, meldung: None });
                    }
                    _ => {}
                }
                neu_zeichnen = true;
            }
            6 => {
                let s = sys::maus(7);
                let (sx, sy) = ((s >> 16) as i16 as i32, s as i16 as i32);
                if let Some(t) = tag.as_mut() {
                    // Tagesansicht: senkrecht blättern
                    if sy != 0 {
                        let n = am_tag(&termine, kern::zeit::tage_aus_datum(j, m, t.d)).len();
                        let oben = (t.oben as i32 + sy.signum()).clamp(0, n.saturating_sub(ZEILEN) as i32) as usize;
                        if oben != t.oben {
                            t.oben = oben;
                            neu_zeichnen = true;
                        }
                    }
                } else if sx != 0 || sy != 0 {
                    let jetzt = sys::zeitzaehler();
                    if jetzt.wrapping_sub(wisch_t) > 30 {
                        wisch = 0;
                        fertig = false;
                    }
                    wisch_t = jetzt;
                    // nach links/oben wischen (Inhalt weiter) = nächster Monat
                    wisch += if sx.abs() >= sy.abs() { sx } else { sy };
                    if !fertig && wisch.abs() >= 5 {
                        fertig = true;
                        neu = Some(verschieben(j, m, wisch.signum()));
                    }
                }
            }
            _ => {}
        }
        if let Some((nj, nm)) = neu
            && (nj, nm) != (j, m)
        {
            (j, m) = (nj, nm);
            neu_zeichnen = true;
        }
        if neu_zeichnen {
            match &tag {
                Some(t) => zeichnen_tag(j, m, t, &termine),
                None => zeichnen(j, m, &termine),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monate_und_wochentage() {
        assert_eq!(tage_im_monat(2026, 2), 28);
        assert_eq!(tage_im_monat(2028, 2), 29);
        assert_eq!(tage_im_monat(2026, 11), 30);
        assert_eq!(tage_im_monat(2026, 12), 31);
        // 1.11.2026 ist ein Sonntag, 1.12.2026 ein Dienstag
        assert_eq!(erster_spalte(2026, 11), 6);
        assert_eq!(erster_spalte(2026, 12), 1);
        assert_eq!(verschieben(2026, 12, 1), (2027, 1));
        assert_eq!(verschieben(2026, 1, -1), (2025, 12));
        assert_eq!(verschieben(2026, 11, -13), (2025, 10));
    }

    /// ISO-Kalenderwochen an den Jahresgrenzen.
    #[test]
    fn kalenderwochen() {
        let kw = |j, m, d| kalenderwoche(kern::zeit::tage_aus_datum(j, m, d));
        assert_eq!(kw(2026, 12, 20), 51, "Sonntag 20.12.2026");
        assert_eq!(kw(2026, 12, 21), 52);
        assert_eq!(kw(2026, 1, 1), 1, "Do 1.1.2026");
        assert_eq!(kw(2027, 1, 1), 53, "Fr 1.1.2027 gehört zu KW 53/2026");
        assert_eq!(kw(2027, 1, 4), 1);
        assert_eq!(kw(2024, 12, 30), 1, "Mo 30.12.2024 ist KW 1/2025");
        assert_eq!(kw(2021, 1, 3), 53, "So 3.1.2021: KW 53/2020");
    }
}
