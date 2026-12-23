//! A1: Notizen – kleiner Texteditor (Auftrag Abschnitt 5).
//!
//! Links die Notizen des Ordners (`*.txt`), rechts der Text. „Neu“ beginnt
//! eine leere Notiz, „Speichern“ schreibt sie (Name aus der ersten Zeile,
//! vorhandene Dateien werden nicht überschrieben, ausser es ist dieselbe
//! Notiz). Antippen des Textes öffnet die Bildschirmtastatur (Textfeld-Fokus
//! samt Lage der Zeile mit der Schreibmarke, die sie nicht verdeckt). Solange
//! sie offen ist, gilt der Schreibmodus: drei Textzeilen oben, die Liste
//! entfällt, „Neu“/„Speichern“ klein daneben. Tasten: Zeichen (auch
//! Umlaute), Rücktaste, Eingabe, Pfeil links/rechts. Ein Tipp in den Text
//! setzt die Schreibmarke dorthin, Wischen rollt ihn (Z97).
//!
//! Ordner: Argument des Programms (Ordner oder Datei, die geöffnet wird –
//! der Dateimanager öffnet so .txt/.ini/.log/.md/.cfg), sonst `/sd0/1/ESP32-OS/Notizen` (eigener Ordner von ESP32-OS auf
//! der SD-Karte), ohne SD-Karte `/rd/1/Notizen` (interne Partition).

use crate::dateimanager;
use crate::textsatz::Satz;
use crate::ui::{self, Art, Bildlauf, Lage, Schrift, Zeichen};
use kern::{datei, sys};

// Fenster (Arbeitsbereich-Koordinaten)
pub const FX: i32 = 20;
pub const FY: i32 = 4;
pub const FW: i32 = 600;
pub const FH: i32 = 306;
/// Liste links: x, Breite, erste Zeile, Zeilenhöhe.
pub const LISTE_X: i32 = 6;
pub const LISTE_W: i32 = 150;
pub const LISTE_Y: i32 = 50;
/// Zeilen ≥ 7 mm (1 px = 0,173 mm), wie Menü- und Kontextmenüzeilen
pub const ZEILE_H: i32 = 42;
/// Ende der Liste (Arbeitsbereich y)
const LISTE_ENDE: i32 = 250;
/// Textbereich rechts.
pub const TEXT_X: i32 = 164;
pub const TEXT_Y: i32 = 50;
pub const TEXT_W: i32 = 424;
pub const TEXT_H: i32 = 172;
/// Knöpfe oben (x, Breite; y 4, Höhe 40).
pub const NEU: (i32, i32) = (6, 70);
pub const SPEICHERN: (i32, i32) = (82, 100);
/// Z41: „Löschen“ (nur bei einer gespeicherten Notiz, nicht im Schreibmodus)
pub const LOESCHEN: (i32, i32) = (188, 100);
pub const KNOPF_Y: i32 = 4;
pub const KNOPF_H: i32 = 40;
/// Grösste Datei, die sich bearbeiten lässt; grössere nur lesen (sonst
/// würde „Speichern“ sie gekürzt zurückschreiben); der Text liegt als
/// `Vec<char>` (4 Byte je Zeichen) im Heap des Programms, Tippen endet
/// ebenfalls bei 64 KB (in UTF-8 gerechnet).
const MAX_DATEI: usize = 64 * 1024;

pub const K_NEU: u32 = 2;
pub const K_SPEICHERN: u32 = 3;
pub const K_TEXT: u32 = 4;
pub const K_LOESCHEN: u32 = 5;
pub const K_EINTRAG: u32 = 100;

/// Platz des Textes im Feld: links und rechts, oben.
const RAND_X: i32 = 6;
const RAND_Y: i32 = 4;

/// Schreibmodus (Bildschirmtastatur offen): Sie bedeckt das Fenster ab
/// Arbeitsbereich-y ≈ 73. Der Text rückt nach oben und zeigt drei Zeilen
/// (die Schreibmarke in der untersten) statt einer; die Liste entfällt,
/// „Neu“ und „Speichern“ stehen klein links daneben.
pub const TEXT_Y_TIPP: i32 = 4;
pub const TEXT_H_TIPP: i32 = 66;
/// Knöpfe im Schreibmodus (x, Breite), gleiche Höhe wie sonst
pub const NEU_TIPP: (i32, i32) = (6, 60);
pub const SPEICHERN_TIPP: (i32, i32) = (70, 88);
const LISTE_ZEILEN: usize = ((LISTE_ENDE - LISTE_Y) / ZEILE_H) as usize;

struct Zustand {
    ordner: String,
    notizen: Vec<String>,
    /// Name der geöffneten Notiz (None = neu, noch nicht gespeichert)
    name: Option<String>,
    text: Vec<char>,
    marke: usize,
    geaendert: bool,
    /// Meldung und ob es gut ging
    status: Option<(String, bool)>,
    /// Tastatur offen: die Zeile der Schreibmarke steht oben (die Tastatur
    /// liegt direkt darunter und ist höher als der Platz darunter)
    fokus: bool,
    /// erste sichtbare Notiz der Liste (Wischen blättert)
    oben: usize,
    /// Datei zu gross oder kein UTF-8: nur lesen
    nur_lesen: bool,
    /// Datei hatte Windows-Zeilenenden (CRLF): beim Speichern wieder so
    crlf: bool,
    /// Ungespeichertes verwerfen: erst beim zweiten Antippen desselben Knopfs
    verwerfen: Option<u32>,
    /// zuletzt gezeichnet im Schreibmodus? (Ein- und Ausblenden der Tastatur
    /// – „Weg“, Taskleiste – meldet sich nicht beim Programm.)
    modus: std::cell::Cell<bool>,
    /// Z97: Schrift und Umbruch, und wie weit der Text gerollt ist
    satz: Satz,
    lauf: Bildlauf,
    /// Tasten kamen ohne Tipp ins Feld (Fernbedienung): Marke zeigen
    tippt: bool,
    /// Weg des Fingers über der Liste, der noch keine Zeile ergab
    listenweg: i32,
}

/// Schreibmodus: eigener Textfokus und die Tastatur ist zu sehen (nach
/// „Weg“ wieder die volle Ansicht – das Ausblenden zeichnet das Fenster neu).
/// Review Z26: nur mit dem eigenen Textfokus – nimmt ein anderes Programm
/// ihn (Adressleiste im Browser), gilt hier wieder die volle Ansicht.
fn schreibmodus(z: &Zustand) -> bool {
    z.fokus && sys::textfeld_mit_fokus().is_some_and(|t| Some(t) == kern::eigene_tid()) && sys::tastatur_soll().0
}

/// Textbereich: (y, Höhe) je nach Modus.
fn lage(z: &Zustand) -> (i32, i32) {
    if schreibmodus(z) { (TEXT_Y_TIPP, TEXT_H_TIPP) } else { (TEXT_Y, TEXT_H) }
}

fn t(en: &'static str, de: &'static str) -> &'static str {
    kern::sprache::t(en, de)
}

fn verbinden(ordner: &str, name: &str) -> String {
    if ordner.ends_with('/') { format!("{ordner}{name}") } else { format!("{ordner}/{name}") }
}

/// Standardordner: eigener Ordner auf der SD-Karte, sonst intern.
fn standard_ordner() -> String {
    if dateimanager::art("/sd0/1/ESP32-OS") == Some(true) {
        "/sd0/1/ESP32-OS/Notizen".into()
    } else {
        "/rd/1/Notizen".into()
    }
}

/// Erste Notiz im Standardordner (fürs Widget, solange keine offen war).
pub(crate) fn erste() -> Option<String> {
    let o = standard_ordner();
    notizen_lesen(&o).first().map(|n| verbinden(&o, n))
}

/// Anfang einer Notiz, höchstens `max` Byte (fürs Widget).
pub(crate) fn anfang(pfad: &str, max: usize) -> Option<String> {
    let mut v = vec![0u8; max];
    let (c, n) = datei::lesen(pfad, 0, &mut v);
    v.truncate(n as usize);
    (c == datei::OK || c == datei::EOF).then(|| String::from_utf8_lossy(&v).into_owned())
}

/// Notizen des Ordners (`*.txt`, nach Namen).
fn notizen_lesen(ordner: &str) -> Vec<String> {
    dateimanager::lesen(ordner)
        .map(|v| v.into_iter().filter(|e| !e.ordner && e.name.to_lowercase().ends_with(".txt")).map(|e| e.name).collect())
        .unwrap_or_default()
}

/// Wie eine Datei gelesen wurde.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Gelesen {
    Ganz,
    /// grösser als `MAX_DATEI`: abgeschnitten
    Abgeschnitten,
    /// kein gültiges UTF-8 (z. B. Windows-1252): Ersatzzeichen beim Lesen,
    /// Speichern würde die Datei verändern
    KeinUtf8,
}

/// Datei ganz lesen (UTF-8, Fehler ersetzt).
fn datei_lesen(pfad: &str) -> Option<(String, Gelesen)> {
    let mut v = Vec::new();
    let mut puffer = vec![0u8; 4096];
    loop {
        let (c, n) = datei::lesen(pfad, v.len() as u64, &mut puffer);
        if c != datei::OK && c != datei::EOF {
            return None;
        }
        v.extend_from_slice(&puffer[..n as usize]);
        if c == datei::EOF || n == 0 {
            break;
        }
        // grösser als MAX_DATEI: abgeschnitten (zweiter Wert), nur lesen
        if v.len() > MAX_DATEI {
            v.truncate(MAX_DATEI);
            return Some((String::from_utf8_lossy(&v).into_owned(), Gelesen::Abgeschnitten));
        }
    }
    Some(text_aus_bytes(v))
}

fn text_aus_bytes(v: Vec<u8>) -> (String, Gelesen) {
    match String::from_utf8(v) {
        Ok(s) => (s, Gelesen::Ganz),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), Gelesen::KeinUtf8),
    }
}

/// Inhalt zum Speichern (mit CRLF, wenn die Datei sie hatte).
fn inhalt(text: &[char], crlf: bool) -> String {
    let s: String = text.iter().collect();
    if crlf { s.replace('\n', "\r\n") } else { s }
}

/// Grösse des Textes in Byte (UTF-8), wie er gespeichert würde.
fn bytes(text: &[char]) -> usize {
    text.iter().map(|c| c.len_utf8()).sum()
}

/// Name aus der ersten Zeile: höchstens 24 Zeichen, nur unbedenkliche.
fn name_aus_text(text: &[char]) -> String {
    let erste: String = text.iter().take_while(|&&c| c != '\n').collect();
    let mut n: String = erste
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' })
        .take(24)
        .collect::<String>()
        .trim()
        .to_string();
    if n.is_empty() {
        n = t("Note", "Notiz").into();
    }
    format!("{n}.txt")
}

impl Zustand {
    fn zeilen(&self) -> Vec<usize> {
        self.satz.zeilen(&self.text, TEXT_W - 2 * RAND_X)
    }

    /// Text neu setzen, wenn Stil oder Zeichen es verlangen.
    fn satz_pruefen(&mut self, neu: Option<char>) {
        if !self.satz.passt(neu) {
            self.satz = Satz::fuer(&self.text);
        }
    }

    /// Text so rollen, dass die Schreibmarke zu sehen ist.
    fn marke_zeigen(&mut self) {
        let zeilen = self.zeilen();
        let i = zeile_von(&zeilen, self.marke) as i32;
        let (zh, sicht) = (self.satz.zeile(), lage(self).1 - 2 * RAND_Y);
        // ganze Zeilen: oben stünde sonst eine angeschnittene
        self.lauf.zeigen(i, zh, zeilen.len() as i32 * zh, sicht / zh * zh);
    }

    /// Um `px` rollen; true = hat sich bewegt.
    fn rollen(&mut self, px: i32) -> bool {
        let inhalt = self.zeilen().len() as i32 * self.satz.zeile();
        self.lauf.schieben(px, inhalt, lage(self).1 - 2 * RAND_Y)
    }

    /// Stelle im Text beim Punkt (x, y) des Arbeitsbereichs.
    fn stelle_bei(&self, x: i32, y: i32) -> usize {
        let zeilen = self.zeilen();
        let i = (y - lage(self).0 - RAND_Y + self.lauf.oben).div_euclid(self.satz.zeile());
        if i >= zeilen.len() as i32 {
            // unter dem Text: ans Ende
            return self.text.len();
        }
        let i = i.max(0) as usize;
        self.satz.stelle_bei(&self.text, zeilen[i], zeilen.get(i + 1).copied().unwrap_or(self.text.len()), x - TEXT_X - RAND_X)
    }
}

/// Zeile, in der die Stelle `marke` steht.
fn zeile_von(zeilen: &[usize], marke: usize) -> usize {
    zeilen.iter().rposition(|&a| a <= marke).unwrap_or(0)
}

/// Bildschirmzeile der Schreibmarke (Arbeitsbereich-Koordinate y).
fn marke_y(z: &Zustand) -> i32 {
    lage(z).0 + RAND_Y + zeile_von(&z.zeilen(), z.marke) as i32 * z.satz.zeile() - z.lauf.oben
}

/// Lage des Textfelds für die Bildschirmtastatur: die Zeile der
/// Schreibmarke – die Tastatur verdeckt sie nicht.
/// Im Schreibmodus der ganze (niedrige) Textbereich: Die Tastatur steht
/// dann fest darunter und springt nicht mit der Schreibmarke.
fn feld_melden(z: &Zustand) {
    if schreibmodus(z) {
        sys::textfeld_lage(TEXT_X, TEXT_Y_TIPP, TEXT_W, TEXT_H_TIPP);
    } else {
        sys::textfeld_lage(TEXT_X, marke_y(z) - 2, TEXT_W, z.satz.zeile() + 2);
    }
}

/// Länge des zuletzt gezeichneten Textes (für Tests).
static ZEICHEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

pub fn zeichen_zuletzt() -> u32 {
    ZEICHEN.load(core::sync::atomic::Ordering::Relaxed)
}

fn zeichnen(z: &mut Zustand) {
    let f = ui::farben();
    z.satz_pruefen(None);
    if z.fokus || z.tippt {
        z.marke_zeigen();
    } else {
        // (nach dem Ausblenden der Tastatur ist mehr Platz)
        z.rollen(0);
    }
    let z = &*z;
    sys::neuzeichnen(1);
    let titel = match &z.name {
        Some(n) => format!("{n}{}", if z.geaendert { " *" } else { "" }),
        None => format!("{}{}", t("New note", "Neue Notiz"), if z.geaendert { " *" } else { "" }),
    };
    let titel = format!("{} - {titel}", t("Notes", "Notizen"));
    sys::fenster_fuellend((FX, FY, FW, FH), ui::fenstergrund(0xF2F0EA), &titel);
    // Funktion 0 setzt den Titel nur beim Anlegen (71.1 danach)
    sys::titel(&titel);
    ui::seite();
    let tipp = schreibmodus(z);
    z.modus.set(tipp);
    let (neu, speichern) = if tipp { (NEU_TIPP, SPEICHERN_TIPP) } else { (NEU, SPEICHERN) };
    let lage = |(x, w): (i32, i32)| -> Lage { (x, KNOPF_Y, w, KNOPF_H) };
    ui::knopf(K_NEU, lage(neu), Art::Normal, t("New", "Neu"));
    let speicherbar = z.geaendert && !z.nur_lesen;
    // auch ohne Änderung antippbar (sagt, warum nichts geschieht)
    ui::knopf(K_SPEICHERN, lage(speichern), if speicherbar { Art::Haupt } else { Art::Normal }, t("Save", "Speichern"));
    // Z41: Löschen – zweimal tippen (wie beim Verwerfen), dann Papierkorb
    if !tipp && z.name.is_some() && !z.nur_lesen {
        let scharf = z.verwerfen == Some(K_LOESCHEN);
        ui::knopf(K_LOESCHEN, lage(LOESCHEN), if scharf { Art::Gefahr } else { Art::Normal }, t("Delete", "Löschen"));
    }
    // Liste (ab `oben`; Wischen blättert) – im Schreibmodus läge sie unter
    // der Tastatur
    if !tipp {
        let hoch = LISTE_ZEILEN as i32 * ZEILE_H;
        let k = kern::glas::desktop();
        let alt = kern::thema::oldschool();
        sys::malen(|m| {
            for (i, n) in z.notizen.iter().enumerate().skip(z.oben).take(LISTE_ZEILEN).filter(|_| alt) {
                // früher: je Notiz ein weisser Knopf, die offene blau getönt
                let l = (LISTE_X, LISTE_Y + (i - z.oben) as i32 * ZEILE_H, LISTE_W, ZEILE_H - 2);
                ui::alt_knopf(m, l, if z.name.as_deref() == Some(n.as_str()) { 0xCFE0F5 } else { 0xFFFFFF });
                ui::z_text(m, l.0 + 8, l.1 + l.3 / 2, l.2 - 12, Schrift::Text, n.trim_end_matches(".txt"), kern::thema::alt(0x202020));
            }
            if alt {
                if z.notizen.is_empty() {
                    ui::z_text(m, LISTE_X + 4, LISTE_Y + 14, LISTE_W, Schrift::Text, t("(no notes)", "(keine Notizen)"), f.text3);
                }
                return;
            }
            let schirm = (m.schirm.0 + m.ox, m.schirm.1 + m.oy);
            ui::z_glas(m, (LISTE_X - 2, LISTE_Y - 3, LISTE_W + 4, hoch + 5), 14, &f.seite, k.as_deref(), schirm, false);
            for (i, n) in z.notizen.iter().enumerate().skip(z.oben).take(LISTE_ZEILEN) {
                let y = LISTE_Y + (i - z.oben) as i32 * ZEILE_H;
                let gewaehlt = z.name.as_deref() == Some(n.as_str());
                if gewaehlt {
                    ui::z_auswahl(m, (LISTE_X + 2, y, LISTE_W - 4, ZEILE_H - 2));
                }
                ui::z_text(m, LISTE_X + 12, y + ZEILE_H / 2 - 1, LISTE_W - 22, if gewaehlt { Schrift::TextFett } else { Schrift::Text }, n.trim_end_matches(".txt"), f.text);
            }
            if z.notizen.is_empty() {
                ui::z_zeichen(m, LISTE_X + LISTE_W / 2, LISTE_Y + hoch / 2 - 14, 24, Zeichen::Stift, f.text3);
                ui::z_mitte(m, LISTE_X, LISTE_Y + hoch / 2 + 12, LISTE_W, Schrift::Klein, t("No notes yet", "Noch keine Notizen"), f.text2);
            }
            ui::z_bildlauf(m, f, (LISTE_X + LISTE_W - 3, LISTE_Y + 4, 3, hoch - 8), z.notizen.len() as i32, LISTE_ZEILEN as i32, z.oben as i32);
        });
        for i in (z.oben..z.notizen.len()).take(LISTE_ZEILEN) {
            ui::ziel(K_EINTRAG + i as u32, (LISTE_X, LISTE_Y + (i - z.oben) as i32 * ZEILE_H, LISTE_W, ZEILE_H - 1));
        }
    }
    // Textbereich (als Knopf: Antippen öffnet die Tastatur)
    let (ty, th) = self::lage(z);
    ui::ziel(K_TEXT, (TEXT_X, ty, TEXT_W, th));
    text_zeichnen(z);
    if let Some((s, gut)) = z.status.as_ref().filter(|_| !tipp) {
        ui::meldung((TEXT_X, TEXT_Y + TEXT_H + 3, TEXT_W, 28), s, *gut);
    }
    sys::neuzeichnen(2);
}

/// Q1: nur der Textbereich (beim Tippen – vorher zeichnete jeder
/// Tastendruck das ganze Fenster neu: am Board 174 725 px je Bild, 15,9
/// Bilder/s bei schnellem Tippen).
fn text_zeichnen(z: &Zustand) {
    ZEICHEN.store(z.text.len() as u32, core::sync::atomic::Ordering::Relaxed);
    let (ty, th) = lage(z);
    let f = ui::farben();
    let alt = kern::thema::oldschool();
    sys::neuzeichnen(3);
    ui::grund((TEXT_X, ty, TEXT_W, th));
    sys::malen(|m| ui::z_schleier(m, (TEXT_X, ty, TEXT_W, th), 12, (f.flaeche, 256)));
    if z.text.is_empty() && !z.fokus && !alt {
        ui::text(TEXT_X + 14, ty + 18, TEXT_W - 20, Schrift::Text, t("Tap here to write", "Hier tippen zum Schreiben"), f.text3);
    }
    let zeilen = z.zeilen();
    let marke_zeile = zeile_von(&zeilen, z.marke);
    let (zh, sicht) = (z.satz.zeile(), th - 2 * RAND_Y);
    // (beim Schreiben ist jede Zeile ganz zu lesen)
    let schreibt = z.fokus || z.tippt;
    let kanten = ui::Kanten::merken((TEXT_X, ty + RAND_Y, TEXT_W, sicht), if schreibt { 0 } else { z.lauf.oben }, if schreibt { 0 } else { zeilen.len() as i32 * zh });
    sys::malbereich(Some((TEXT_X, ty + RAND_Y, TEXT_W, sicht)));
    for (j, y) in z.lauf.zeilen(zeilen.len(), zh, sicht) {
        let (a, ende) = (zeilen[j], zeilen.get(j + 1).copied().unwrap_or(z.text.len()));
        let s: String = z.text[a..ende].iter().filter(|&&c| c != '\n').collect();
        let y = ty + RAND_Y + y;
        // (die Marke steht nur, wo getippt wird; früher stand sie immer da)
        let marke = (j == marke_zeile && (z.fokus || z.tippt || alt)).then(|| z.satz.weite(&z.text, a, z.marke));
        sys::malen(|m| {
            z.satz.malen(m, TEXT_X + RAND_X, y, &s, f.text);
            if let Some(x) = marke {
                m.fuellen565(TEXT_X + RAND_X + x, y + 1, 2, zh - 2, kern::grafik::zu565(if alt { 0xC03020 } else { kern::thema::akzent() }));
            }
        });
    }
    kanten.malen();
    sys::malen(|m| ui::z_bildlauf(m, f, (TEXT_X + TEXT_W - 5, ty + 8, 3, th - 16), zeilen.len() as i32 * zh, sicht, z.lauf.oben));
    sys::malbereich(None);
    sys::neuzeichnen(2);
}

fn oeffnen(z: &mut Zustand, name: &str) {
    match datei_lesen(&verbinden(&z.ordner, name)) {
        Some((s, gelesen)) => {
            z.crlf = s.contains("\r\n");
            z.text = s.chars().filter(|&c| c != '\r').collect();
            z.marke = z.text.len();
            (z.satz, z.lauf, z.tippt) = (Satz::fuer(&z.text), Bildlauf::default(), false);
            if z.ordner == standard_ordner() && name.to_lowercase().ends_with(".txt") {
                crate::notizkachel::benutzt(&verbinden(&z.ordner, name));
            }
            z.name = Some(name.into());
            z.geaendert = false;
            z.nur_lesen = gelesen != Gelesen::Ganz;
            z.status = match gelesen {
                Gelesen::Ganz => None,
                Gelesen::Abgeschnitten => Some((t("File too large (over 64 KB) - read only", "Datei zu gross (über 64 KB) - nur lesen").to_string(), false)),
                Gelesen::KeinUtf8 => Some((t("Not UTF-8 text - read only", "Kein UTF-8-Text - nur lesen").to_string(), false)),
            };
        }
        None => z.status = Some((format!("{} {name}", t("Cannot open", "Nicht zu öffnen:")), false)),
    }
}

/// Z41: geöffnete Notiz löschen – in den Papierkorb des Geräts (ohne
/// Papierkorb endgültig), danach eine leere neue Notiz.
fn loeschen(z: &mut Zustand) {
    let Some(name) = z.name.clone() else { return };
    let pfad = verbinden(&z.ordner, &name);
    let r = match dateimanager::papierkorb_von(&pfad) {
        Some(korb) => dateimanager::in_papierkorb(&pfad, &korb).map(|_| ()),
        None => dateimanager::loeschen(&pfad),
    };
    match r {
        Ok(()) => {
            sys::debug_text(&format!("Notizen: gelöscht {pfad}"));
            crate::notizkachel::geaendert();
            z.name = None;
            z.text.clear();
            z.marke = 0;
            z.geaendert = false;
            z.crlf = false;
            z.notizen = notizen_lesen(&z.ordner);
            z.oben = z.oben.min(z.notizen.len().saturating_sub(LISTE_ZEILEN));
            z.status = Some((format!("{} {name}", t("Deleted:", "Gelöscht:")), true));
        }
        Err(c) => z.status = Some((format!("{} ({})", t("Delete failed", "Löschen fehlgeschlagen"), dateimanager::fehlertext(c)), false)),
    }
}

fn speichern(z: &mut Zustand) {
    if dateimanager::art(&z.ordner).is_none() && datei::ordner_erstellen(&z.ordner) != datei::OK {
        z.status = Some((format!("{} {}", t("Cannot create folder", "Ordner nicht anlegbar:"), z.ordner), false));
        return;
    }
    let name = match &z.name {
        Some(n) => n.clone(),
        None => {
            let wunsch = name_aus_text(&z.text);
            match dateimanager::freier_name(&z.ordner, &wunsch) {
                Some(n) => n,
                None => {
                    z.status = Some((t("No free file name", "Kein freier Dateiname").into(), false));
                    return;
                }
            }
        }
    };
    let pfad = verbinden(&z.ordner, &name);
    let inhalt = inhalt(&z.text, z.crlf);
    let (c, _) = datei::erstellen(&pfad, inhalt.as_bytes());
    if c != datei::OK {
        z.status = Some((format!("{} ({})", t("Save failed", "Speichern fehlgeschlagen"), dateimanager::fehlertext(c)), false));
        return;
    }
    sys::debug_text(&format!("Notizen: gespeichert {pfad} ({} Byte)", inhalt.len()));
    if z.ordner == standard_ordner() {
        crate::notizkachel::benutzt(&pfad);
    }
    z.name = Some(name.clone());
    z.geaendert = false;
    z.notizen = notizen_lesen(&z.ordner);
    z.status = Some((format!("{} {name}", t("Saved:", "Gespeichert:")), true));
}

/// Taste (Funktion 2): Zeichen, Rücktaste, Eingabe, Pfeile.
fn taste(z: &mut Zustand, code: u32) -> bool {
    // zu grosse Datei: nur Pfeile (lesen), keine Änderung
    if z.nur_lesen && !matches!((code >> 8) & 0xFF, 0xB0 | 0xB3) {
        return false;
    }
    z.verwerfen = None;
    let zeichen = if code & 0xFF == 3 {
        char::from_u32(code >> 16)
    } else {
        match (code >> 8) & 0xFF {
            8 => {
                if z.marke > 0 {
                    z.marke -= 1;
                    z.text.remove(z.marke);
                    z.geaendert = true;
                }
                return true;
            }
            13 => Some('\n'),
            0xB0 => {
                z.marke = z.marke.saturating_sub(1);
                return true;
            }
            0xB3 => {
                z.marke = (z.marke + 1).min(z.text.len());
                return true;
            }
            // übrige Sondertasten (hoch/runter, Pos1/Ende, Entf …) sind
            // keine Zeichen
            0xB1..=0xB9 => return false,
            c if c >= 32 => char::from_u32(kern::schrift::cp866_zu_uni(c as u8)),
            _ => None,
        }
    };
    match zeichen {
        // Grenze in Byte wie beim Öffnen (Umlaute zählen doppelt)
        Some(c) if bytes(&z.text) + c.len_utf8() <= MAX_DATEI => {
            z.text.insert(z.marke, c);
            z.satz_pruefen(Some(c));
            z.marke += 1;
            z.geaendert = true;
            true
        }
        _ => false,
    }
}

/// Programm „notizen“.
pub fn programm() {
    let arg = kern::argumente();
    let arg = arg.trim();
    // Argument: Datei (aus dem Dateimanager, auch .ini/.log/.md/.cfg) oder Ordner
    let ist_datei = dateimanager::art(arg) == Some(false) || arg.to_lowercase().ends_with(".txt");
    let (ordner, datei_name) = if ist_datei {
        match arg.rfind('/') {
            Some(i) => (arg[..i].to_string(), Some(arg[i + 1..].to_string())),
            None => (standard_ordner(), Some(arg.to_string())),
        }
    } else if !arg.is_empty() {
        (arg.to_string(), None)
    } else {
        (standard_ordner(), None)
    };
    let mut z = Zustand { notizen: notizen_lesen(&ordner), ordner, name: None, text: Vec::new(), marke: 0, geaendert: false, status: None, fokus: false, oben: 0, nur_lesen: false, crlf: false, verwerfen: None, modus: std::cell::Cell::new(false), satz: Satz::fuer(&[]), lauf: Bildlauf::default(), tippt: false, listenweg: 0 };
    // Ereignisse: Neuzeichnen, Tasten, Knöpfe, Maus (Wischen = Scrollen)
    sys::maske(0x27);
    if let Some(n) = datei_name {
        oeffnen(&mut z, &n);
    }
    sys::debug_text(&format!("Notizen: Ordner {}, {} Notizen", z.ordner, z.notizen.len()));
    loop {
        // Mit Textfokus alle 0,2 s nachsehen, ob die Tastatur noch so steht
        // wie gezeichnet (Schreibmodus an/aus)
        let e = if z.fokus { sys::warte_ereignis_max(20) } else { sys::warte_ereignis() };
        match e {
            0 if schreibmodus(&z) != z.modus.get() => {
                zeichnen(&mut z);
                feld_melden(&z);
            }
            1 => {
                // Review Z26: Lage des Felds auch hier – fällt ein
                // Moduswechsel auf ein Neuzeichnen, sähe Ereignis 0 ihn nicht
                zeichnen(&mut z);
                if z.fokus {
                    feld_melden(&z);
                }
            }
            2 => {
                let mut neu = false;
                // Titel (*), Speichern-Knopf und Meldung ändern sich nur
                // beim ersten Tastendruck bzw. selten: dann ganzes Fenster,
                // sonst nur der Text (Q1)
                let vorher = (z.geaendert, z.status.clone());
                loop {
                    let c = sys::taste();
                    if c & 0xFF == 1 {
                        break;
                    }
                    neu |= taste(&mut z, c);
                }
                if neu {
                    z.tippt = true;
                    // Review Z26: Modus inzwischen gewechselt (Taskleiste) –
                    // ganzes Fenster, sonst stünde der Text im alten Rahmen
                    if vorher == (z.geaendert, z.status.clone()) && schreibmodus(&z) == z.modus.get() {
                        {
                            z.marke_zeigen();
                            text_zeichnen(&z);
                        }
                    } else {
                        zeichnen(&mut z);
                    }
                    feld_melden(&z);
                }
            }
            3 => {
                let id = sys::knopf_id() >> 8;
                match id {
                    1 if z.geaendert && !z.nur_lesen && z.verwerfen != Some(1) => {
                        // Schliessen verwirft Ungespeichertes erst beim zweiten Tipp
                        z.verwerfen = Some(1);
                        z.status = Some((t("Not saved - tap X again to close", "Nicht gespeichert - nochmal X zum Schliessen").into(), false));
                        // Tastatur zu, sonst verdeckt sie die Warnung
                        sys::textfeld_fokus(false);
                        z.fokus = false;
                    }
                    1 => {
                        sys::textfeld_fokus(false);
                        return;
                    }
                    K_NEU | K_EINTRAG.. if z.geaendert && !z.nur_lesen && z.verwerfen != Some(id) => {
                        // Ungespeichertes nicht stillschweigend verwerfen
                        z.verwerfen = Some(id);
                        z.status = Some((t("Not saved - tap again to discard", "Nicht gespeichert - nochmal tippen zum Verwerfen").into(), false));
                        // Tastatur zu, sonst verdeckt sie die Warnung
                        sys::textfeld_fokus(false);
                        z.fokus = false;
                    }
                    K_NEU => {
                        z.verwerfen = None;
                        z.nur_lesen = false;
                        z.crlf = false;
                        z.name = None;
                        z.text.clear();
                        z.marke = 0;
                        (z.satz, z.lauf, z.tippt) = (Satz::fuer(&[]), Bildlauf::default(), false);
                        z.geaendert = false;
                        z.status = None;
                        sys::textfeld_fokus(false);
                        z.fokus = false;
                    }
                    K_LOESCHEN if z.name.is_some() && !z.nur_lesen && z.verwerfen != Some(K_LOESCHEN) => {
                        z.verwerfen = Some(K_LOESCHEN);
                        z.status = Some((t("Tap Delete again to delete the note", "Nochmal Löschen tippen zum Löschen").into(), false));
                        sys::textfeld_fokus(false);
                        z.fokus = false;
                    }
                    K_LOESCHEN if z.name.is_some() && !z.nur_lesen => {
                        z.verwerfen = None;
                        loeschen(&mut z);
                        sys::textfeld_fokus(false);
                        z.fokus = false;
                    }
                    K_SPEICHERN if z.nur_lesen => {
                        z.status = Some((t("File too large (over 64 KB) - read only", "Datei zu gross (über 64 KB) - nur lesen").into(), false));
                        sys::textfeld_fokus(false);
                        z.fokus = false;
                    }
                    K_SPEICHERN => {
                        z.verwerfen = None;
                        speichern(&mut z);
                        sys::textfeld_fokus(false);
                        z.fokus = false;
                    }
                    K_TEXT => {
                        z.verwerfen = None;
                        // Die Schreibmarke kommt dorthin, wo der Finger war
                        let p = sys::maus(1);
                        z.marke = z.stelle_bei((p >> 16) as u16 as i16 as i32, p as u16 as i16 as i32);
                        // Tastatur auf, ohne den Text zu verdecken (auch
                        // nach „Weg“ wieder)
                        sys::textfeld_angetippt();
                        z.fokus = true;
                        zeichnen(&mut z);
                        feld_melden(&z);
                    }
                    i if i >= K_EINTRAG => {
                        z.verwerfen = None;
                        if let Some(n) = z.notizen.get((i - K_EINTRAG) as usize).cloned() {
                            oeffnen(&mut z, &n);
                        }
                        sys::textfeld_fokus(false);
                        z.fokus = false;
                    }
                    _ => {}
                }
                zeichnen(&mut z);
            }
            6 => {
                let px = sys::rollen().1;
                if (sys::maus(1) >> 16) as u16 as i16 as i32 >= TEXT_X - 6 || z.modus.get() {
                    // über dem Text: ihn rollen
                    z.tippt = false;
                    if z.rollen(px) {
                        text_zeichnen(&z);
                    }
                    continue;
                }
                // Wischen blättert die Liste (mehr Notizen als Zeilen)
                z.listenweg += px;
                let s = z.listenweg / (ZEILE_H / 2);
                z.listenweg -= s * (ZEILE_H / 2);
                let max = z.notizen.len().saturating_sub(LISTE_ZEILEN);
                let neu = (z.oben as i32 + s).clamp(0, max as i32) as usize;
                if neu != z.oben {
                    z.oben = neu;
                    zeichnen(&mut z);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kodierung_und_zeilenenden() {
        assert_eq!(text_aus_bytes("Grüsse\r\nZeile".into()), ("Grüsse\r\nZeile".to_string(), Gelesen::Ganz));
        // „ä“ in Windows-1252 (0xE4) ist kein UTF-8: nur lesen
        let (s, g) = text_aus_bytes(b"K\xE4se".to_vec());
        assert_eq!((s.as_str(), g), ("K\u{FFFD}se", Gelesen::KeinUtf8));
        let text: Vec<char> = "a\nb\n".chars().collect();
        assert_eq!(inhalt(&text, true), "a\r\nb\r\n");
        assert_eq!(inhalt(&text, false), "a\nb\n");
        assert_eq!(bytes(&"aä€".chars().collect::<Vec<_>>()), 1 + 2 + 3);
    }
}
