//! Fenstersystem, Ereignisse und Eingabe nach KolibriOS-Vorbild.
//!
//! Jeder Faden (Slot) hat höchstens ein Fenster mit eigenem RGB565-Puffer.
//! Programme zeichnen nur in ihren Puffer; der Compositor setzt Hintergrund
//! und Fenster in Stapelreihenfolge zusammen. Aufdecken braucht deshalb kein
//! Neuzeichnen durch das Programm. Rahmen und Kopf zeichnet der Kern.
//!
//! Alles liegt in einer `Welt` unter einer Sperre; wartende Fäden schlafen an
//! einer gemeinsamen Bedingungsvariable.

use crate::grafik::{Clip, Ecken, Farbwelt, Puffer, Zeichner, zu565};
use crate::schrift::{self, Kodierung};
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};

/// Kopf-Bitmaps eines geladenen Skins ([links, oper, basis]), schon skaliert.
#[derive(Clone, Debug)]
pub struct KopfBilder {
    pub aktiv: [crate::skin::Bild; 3],
    pub inaktiv: [crate::skin::Bild; 3],
}

/// Skin-Werte des Fensterrahmens (KolibriOS: Funktion 48.4/48.7,
/// `skincode.inc`). Ohne geladenen Skin: einfache Farbfläche.
#[derive(Clone, Debug)]
pub struct Skin {
    pub hoehe: i32,
    /// (innen, aussen, rahmen) für aktive / inaktive Fenster.
    pub rahmen_aktiv: (u32, u32, u32),
    pub rahmen_inaktiv: (u32, u32, u32),
    /// Kopffarben ohne Bitmaps.
    pub kopf_aktiv: u32,
    pub kopf_inaktiv: u32,
    /// Schliessen-/Minimieren-Knopf: (x, y, w, h), x < 0 = vom rechten Rand.
    pub knopf_zu: (i32, i32, i32, i32),
    pub knopf_min: (i32, i32, i32, i32),
    /// Titelbereich: links, oben, rechts, unten (48.7).
    pub raender: (i32, i32, i32, i32),
    pub bilder: Option<std::sync::Arc<KopfBilder>>,
    /// Touch-Vergrösserung des Skins.
    pub skala: i32,
    /// Z81: eigene Titelleiste „Federform“ statt der KolibriOS-Bilder.
    pub modern: bool,
}

impl Default for Skin {
    fn default() -> Skin {
        Skin {
            hoehe: 22,
            rahmen_aktiv: (0x1A2C44, 0x1A2C44, 0x2E5A8A),
            rahmen_inaktiv: (0x4A5A6E, 0x4A5A6E, 0x6B7F96),
            kopf_aktiv: 0x2E5A8A,
            kopf_inaktiv: 0x6B7F96,
            knopf_zu: (-20, 3, 16, 16),
            knopf_min: (-38, 3, 16, 16),
            raender: (8, 4, 44, 2),
            bilder: None,
            modern: false,
            skala: 1,
        }
    }
}

/// Fester Fensterrahmen der Skin-Fenster: 1 + 3 + 1 Pixel (KolibriOS).
pub const RAHMEN: i32 = 5;

/// Standardfarben (Funktion 48.3, 10 Einträge).
pub const STANDARDFARBEN: [u32; 10] = [
    0x2E5A8A, // frame
    0x2E5A8A, // grab
    0x8A8A8A, // work_dark
    0xFFFFFF, // work_light
    0xFFFFFF, // grab_text
    0xE6E6E6, // work
    0x3A7AC0, // work_button
    0xFFFFFF, // work_button_text
    0x000000, // work_text
    0x404040, // graph
];

#[derive(Clone, Debug)]
pub struct Knopf {
    pub id: u32,
    /// In Fensterkoordinaten.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub kein_rahmen: bool,
    pub system: bool,
}

/// Bild eines Fensters.
pub type Bild = std::sync::Arc<Mutex<Puffer>>;

pub struct Fenster {
    pub x: i32,
    pub y: i32,
    /// Echte Grösse (KolibriOS-Grösse + 1).
    pub w: i32,
    pub h: i32,
    /// Y: 0..4 (Funktion 0).
    pub stil: u32,
    /// X-Bits: 1 Titel, 2 relativ zum Arbeitsbereich, 4 nicht füllen, 8 Verlauf.
    pub flags: u32,
    pub arbeit: u32,
    pub kopf: u32,
    pub titel: String,
    /// Z159: Titel, mit dem das Programm das Fenster zuletzt definiert hat
    pub titel_zuletzt: String,
    /// Bild des Fensters, mit eigener Sperre (Z95): Sein Programm zeichnet
    /// hinein, ohne die Fensterwelt zu sperren – Anzeige und Finger laufen
    /// weiter. Reihenfolge: erst die Welt, dann das Bild, nie umgekehrt.
    pub buf: Bild,
    /// Rahmen und Titel sollten neu, während das Programm zeichnete: es holt
    /// das nach (`rahmen_neu`).
    pub rahmen_offen: bool,
    pub knoepfe: Vec<Knopf>,
    /// Q2.3: Knöpfe vor dem laufenden Neuzeichnen (12.1 bis 12.2) – ein
    /// Druck in dieser Zeit findet seinen Knopf hier (vorher ging er
    /// verloren: Taskleiste beim schnellen Auf und Zu des Startmenüs).
    pub knoepfe_vorher: Vec<Knopf>,
    pub minimiert: bool,
    /// Gespeicherte Lage vor dem Maximieren.
    pub vor_max: Option<(i32, i32, i32, i32)>,
    /// ESP32-OS (Z102): Innenrand (links, oben, rechts, unten) zwischen Rahmen
    /// und Arbeitsbereich, siehe [`crate::sys::fenster_fuellend`].
    pub innenrand: (i32, i32, i32, i32),
    pub immer_oben: bool,
    pub unbeweglich: bool,
    /// ESP32-OS (Z116): Fenster zu einem anderen desselben Programms
    /// (Rückfrage, Dialog). Es minimiert nur mit ihm zusammen und hat im
    /// neuen Aussehen dafür keinen eigenen Knopf.
    pub zugehoerig: bool,
    /// Ebene (Funktion 18.25): -2 Hintergrund, -1 immer hinten, 0 normal,
    /// 1 immer oben. Fenster ≠ 0 werden nie „aktiv“ (kein Tastaturfokus).
    pub ebene: i32,
    /// Zeiger des Fensters (37.5); 0 = Standardpfeil.
    pub zeiger: u32,
    /// Zeichenfläche (Fensterkoordinaten x, y, w, h): Ein Finger, der hier
    /// aufsetzt, drückt sofort die linke Taste und zieht (kein Wischen/
    /// Scrollen) – für Malprogramme (`sys::zeichenflaeche_setzen`).
    pub zeichenflaeche: Option<(i32, i32, i32, i32)>,
    /// Z138: eine zweite (`sys::zeichenflaeche_zweite`)
    pub zeichenflaeche2: Option<(i32, i32, i32, i32)>,
    /// S5: Fenster mit Skin ohne Flag „relativ“ (KolibriOS-Programme, die in
    /// Fensterkoordinaten zeichnen und die Höhe der KolibriOS-Titelleiste
    /// annehmen): Inhalt um so viel nach unten, wie die Touch-Titelleiste
    /// höher ist; das Fenster ist um so viel höher. 0 sonst.
    pub versatz: i32,
    /// Z81: Umriss, mit dem der Rahmen zuletzt gezeichnet wurde, und was der
    /// Grund des Arbeitsbereichs ist (Glas oder eine Farbe).
    pub umriss_rahmen: Umriss,
    pub grund: crate::thema::Grundart,
    /// Z81: nur hier zeichnen (x, y, w, h im Arbeitsbereich), siehe
    /// `sys::malbereich`.
    pub malbereich: Option<(i32, i32, i32, i32)>,
    /// Z81: Der Arbeitsbereich ist eben mit dem Grund gefüllt worden, seither
    /// hat niemand darin gezeichnet (`sys::grund_frisch`).
    pub grund_frisch: bool,
}

/// Z81: hervorgehobener Knopf: Slot, Rechteck im Fenster, bis wann (ns;
/// `u64::MAX` = solange der Finger liegt).
#[derive(Clone, Copy, Debug)]
struct Leuchten {
    slot: usize,
    lage: (i32, i32, i32, i32),
    bis: u64,
}

/// So lange leuchtet ein Knopf nach dem Loslassen nach.
const NACHLEUCHTEN_NS: u64 = 110_000_000;
/// Grössere Knöpfe (ganze Flächen) leuchten nicht.
const LEUCHTEN_MAX: i32 = 60_000;

/// Z81: Neue Fenster blenden ein (Einstellungen → Personalisieren →
/// Animationen; nicht im Stil „KolibriOS“). Am PC aus: die Tests vergleichen
/// Bilder gleich nach dem Öffnen.
pub static BEWEGUNG: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(cfg!(target_os = "espidf"));

/// Z81: Fenster, das gerade erscheint. Bis sein Programm es fertig
/// gezeichnet hat, ist es noch nicht zu sehen (kein halbes Fenster).
#[derive(Clone, Copy, Debug)]
struct Einblenden {
    slot: usize,
    angelegt: u64,
    seit: Option<u64>,
    /// Deckung in 32steln
    anteil: i32,
    /// Stufen bisher (Messwert)
    stufen: u32,
}

/// Messwert fürs Board: Stufen << 16 | Dauer (ms) des letzten Einblendens;
/// der Desktop holt ihn ab und schreibt ihn ins Log.
pub static EINBLENDEN_MESSUNG: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Dauer des Einblendens, und wie lange höchstens auf das Programm gewartet
/// wird.
const EINBLENDEN_NS: u64 = 110_000_000;
const EINBLENDEN_WARTEN_NS: u64 = 600_000_000;
/// So viele Punkte steigt ein Programmfenster dabei auf.
const EINBLENDEN_WEG: i32 = 8;

/// Z81: Radius der Fensterecken: schwebende Fenster, und solche über die
/// ganze Breite (die lassen ringsum etwas Hintergrund frei).
const ECKE_FREI: i32 = 22;
const ECKE_BREIT: i32 = 20;
const LUFT: i32 = 3;
/// Breite des Schattens und wie weit er nach unten rückt.
const SCHATTEN: i32 = 18;
const SCHATTEN_VERSATZ: i32 = 6;
const ECKE_MAX: usize = 24;

/// Umriss eines Fensters: so viel fehlt ringsum, und die Ecken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Umriss {
    pub luft: i32,
    pub ecken: Ecken,
}

/// Bild mit eigener Sperre aus einem Puffer.
pub fn bild_aus(p: Puffer) -> Bild {
    std::sync::Arc::new(Mutex::new(p))
}

impl Fenster {
    /// Bild sperren (wartet, solange das Programm gerade hineinzeichnet).
    pub fn bild(&self) -> MutexGuard<'_, Puffer> {
        self.buf.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Bild sperren, wenn gerade niemand hineinzeichnet.
    fn bild_frei(&self) -> Option<MutexGuard<'_, Puffer>> {
        match self.buf.try_lock() {
            Ok(g) => Some(g),
            Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }

    /// Knopf (Fensterkoordinaten) dazu. Gleicher Knopf (Kennung und Rechteck)
    /// noch einmal: ersetzen statt doppelt anlegen – so zeichnet ein Programm
    /// einen Knopf neu, ohne ihn vorher zu löschen (sonst träfe ein Klick
    /// dazwischen ins Leere). Gleiche Kennung an anderer Stelle bleibt ein
    /// weiterer Knopf (KolibriOS).
    pub(crate) fn knopf_eintragen(&mut self, neu: Knopf) {
        let voll = self.knoepfe.len() >= crate::sys::KNOEPFE_MAX;
        match self.knoepfe.iter_mut().find(|k| !k.system && k.id == neu.id && (k.x, k.y, k.w, k.h) == (neu.x, neu.y, neu.w, neu.h)) {
            Some(k) => k.kein_rahmen = neu.kein_rahmen,
            None if !voll => self.knoepfe.push(neu),
            None => {}
        }
    }

    /// Abbild zum Zeichnen ohne Sperre der Welt: dasselbe Bild, ohne Knöpfe.
    pub(crate) fn abbild(&self) -> Fenster {
        Fenster { titel: self.titel.clone(), titel_zuletzt: String::new(), buf: self.buf.clone(), knoepfe: Vec::new(), knoepfe_vorher: Vec::new(), ..*self }
    }

    /// Z81: Umriss auf dem Bildschirm; Dienste und Fenster ohne Titelleiste
    /// bleiben Rechtecke.
    pub fn umriss(&self, bildschirm_w: i32) -> Umriss {
        if !matches!(self.stil, 3 | 4) || self.ebene != 0 || crate::thema::oldschool() {
            Umriss::default()
        } else if self.w < bildschirm_w {
            Umriss { luft: 0, ecken: Ecken::rund(ECKE_FREI) }
        } else {
            Umriss { luft: LUFT, ecken: Ecken::rund(ECKE_BREIT) }
        }
    }

    /// Alles zwischen Titelleiste und Rahmen (Fenster mit Skin).
    fn inneres(&self, skin: &Skin) -> (i32, i32, i32, i32) {
        (RAHMEN, skin.hoehe, self.w - 2 * RAHMEN, self.h - skin.hoehe - RAHMEN)
    }

    /// Arbeitsbereich (x, y, w, h) relativ zum Fenster.
    pub fn arbeitsbereich(&self, skin: &Skin) -> (i32, i32, i32, i32) {
        match self.stil {
            3 | 4 => {
                let (l, o, r, u) = self.innenrand;
                let (x, y, w, h) = self.inneres(skin);
                (x + l, y + o, w - l - r, h - o - u)
            }
            0 | 2 if self.flags & 1 != 0 => (1, 21, self.w - 2, self.h - 22),
            0 | 2 => (1, 1, self.w - 2, self.h - 2),
            _ => (0, 0, self.w, self.h),
        }
    }

    /// Clientbox wie im KolibriOS-Kern (`window.inc`,
    /// `set_window_clientbox`): mit Flag „relativ“ (0x20 im Stil) der
    /// Arbeitsbereich, sonst das ganze Fenster (0, 0, Breite − 1, Höhe − 1
    /// wie `box`). Gilt für Funktion 9 und 37.1.
    pub fn clientbox(&self, skin: &Skin) -> (i32, i32, i32, i32) {
        if self.flags & 2 != 0 { self.arbeitsbereich(skin) } else { (0, self.versatz, self.w - 1, self.h - 1 - self.versatz) }
    }

    /// Ursprung der Zeichen-, Knopf- und Mauskoordinaten des Programms
    /// (relativ zum Fenster): Arbeitsbereich mit Flag „relativ“, sonst die
    /// Fensterecke (S5: um `versatz` tiefer).
    pub fn ursprung(&self, skin: &Skin) -> (i32, i32) {
        if self.flags & 2 != 0 {
            let (ax, ay, _, _) = self.arbeitsbereich(skin);
            (ax, ay)
        } else {
            (0, self.versatz)
        }
    }

    pub fn enthaelt(&self, x: i32, y: i32) -> bool {
        !self.minimiert && x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// Eintrag der Fensterliste (Taskleiste).
#[derive(Clone, Debug)]
pub struct FensterInfo {
    pub slot: usize,
    pub pid: u32,
    pub tid: u32,
    pub titel: String,
    pub aktiv: bool,
    pub minimiert: bool,
    pub ebene: i32,
}

/// Zustand eines Fadens (KolibriOS-Slot).
pub struct FadenZ {
    pub tid: u32,
    pub pid: u32,
    pub name: String,
    pub maske: u32,
    pub redraw: bool,
    pub tasten: VecDeque<u32>,
    /// Gedrückte Knöpfe (Funktion 17), älteste zuerst. Eine Warteschlange
    /// statt eines Platzes: beim schnellen Tippen auf der Bildschirmtastatur
    /// kommt der nächste Klick, bevor der Dienst den vorigen geholt hat –
    /// mit nur einem Platz überschrieb er ihn (Q2.1).
    pub gedrueckte_knoepfe: VecDeque<u32>,
    /// Q2.2: Das Programm zeichnet gerade neu (Funktion 12.1 bis 12.2), seit
    /// diesem Zeitpunkt (ns). Der Bildschirm übernimmt sein Fenster erst
    /// danach – sonst käme ein halb gezeichnetes Fenster auf den Schirm.
    pub neuzeichnen_seit: Option<u64>,
    /// Z100: Knopf, der eine Ebene zurück führt (0 = keiner), für das
    /// Wischen vom linken Rand; gilt bis zum nächsten ganzen Neuzeichnen.
    pub zurueck: u32,
    /// Innenrand für den nächsten Aufruf von Funktion 0
    pub innenrand: (i32, i32, i32, i32),
    /// ESP32-OS (Z116): Das Fenster dieses Fadens ist eine Rückfrage oder ein
    /// Dialog, auf dessen Antwort das Programm wartet ([`crate::sys::rueckfrage`]).
    pub rueckfrage: bool,
    /// Menü oder Karte, die ein Tipp daneben schliesst ([`crate::sys::klappe`]).
    pub klappe: bool,
    /// Z154: „Schliessen“ gedrückt (1/100 s), siehe [`schliesst`].
    pub zu_ab: Option<u32>,
    /// Z129: nimmt die Finger einzeln entgegen ([`crate::sys::finger_selbst`]),
    /// statt Klicks zu bekommen; noch nicht abgeholte Ereignisse
    pub finger_selbst: bool,
    pub finger: VecDeque<Finger>,
    /// Faden gestartet (ns) – bis zum ersten fertigen Bild, für [`MESSEN`]
    pub geboren: Option<u64>,
    /// dabei nur einen Teil (12.3)
    pub teilweise: bool,
    /// Seit wann der Bildschirm das Fenster am Stück zurückhält (ns).
    /// Höchstens [`NEUZEICHNEN_HALTEN_NS`], dann zeigt ein Bild den Stand –
    /// ein Programm, das ohne Pause neu zeichnet (12.2, gleich wieder
    /// 12.1), stünde sonst still (Review Q2). (Beginn, letzte Prüfung):
    /// eine Lücke von über 50 ms zwischen zwei Prüfungen beginnt neu.
    pub gehalten_seit: Option<(u64, u64)>,
    /// Z81: Das Fenster zeigt eine Liste mit Bildlauf; der zweite Wert
    /// sammelt während des Neuzeichnens. Nur dort rollt der Inhalt nach
    /// einem Wisch aus – wo Wischen eine Geste ist (Blättern, Lenken,
    /// Entsperren), stören die nachlaufenden Schritte.
    pub rollt: (bool, bool),
    /// Rollt immer aus (Browser: eigene Bildlaufleisten).
    pub schwung: bool,
    /// Z81: letzter Knopfdruck, dessen Folgen noch nicht gezeichnet sind
    /// (ns), und der Weg des nächsten Übergangs (`sys::uebergang`).
    pub knopf_um: Option<u64>,
    pub uebergang: i32,
    pub maus_ev: bool,
    /// Ereignis-Bits wie Funktion 37.3 (8–10 gedrückt, 16–18 losgelassen,
    /// 15/23 Rollen) – je Faden, nur für Mausereignisse, die er auch bekommt:
    /// ein kurzes Tippen geht nicht verloren, wenn das Programm den Zustand
    /// erst nach dem Loslassen liest, und Tippen auf die Bildschirmtastatur
    /// zählt nicht als Klick ins Fenster darunter.
    pub maus_ereignisse: u32,
    /// Bildschirmlage des letzten Drückens (ESP32-OS, B8): wer Zustand und
    /// Lage nur abfragt, sieht beim Ziehen sonst schon die spätere Lage –
    /// Text markieren begänne an der falschen Stelle.
    pub druck_lage: Option<(i32, i32)>,
    pub hg_ev: bool,
    pub ipc_ev: bool,
    pub netz_ev: bool,
    pub tasten_modus: u32,
    pub scroll: (i32, i32),
    /// Z95: Weg in Bildpunkten, für Programme, die so genau rollen
    /// (`sys::rollen` einmal gerufen), sonst der Rest bis zum nächsten Schritt
    pub scroll_px: (i32, i32),
    pub px_rollen: bool,
    /// Z110: zählt die Wische (jeder neu aufgesetzte Finger)
    pub wisch_nr: u32,
    /// Zoom-Geste (zwei Finger): Faktor in Tausendstel seit letztem Abholen
    /// und Mittelpunkt (ESP32-OS-Erweiterung).
    pub zoom: (u32, i32, i32),
    pub wartet: bool,
    /// Programm bleibt im dunklen Design hell (Spiele mit festen Farben).
    pub hell: bool,
    pub fenster: Option<Fenster>,
}

impl FadenZ {
    /// Knopfdruck für das Programm (`id << 8`); ist es zu langsam, geht er
    /// verloren.
    fn knopf_melden(&mut self, wert: u32) {
        if self.gedrueckte_knoepfe.len() < KNOPF_PUFFER {
            self.gedrueckte_knoepfe.push_back(wert);
        }
        if wert >> 8 == 1 {
            self.zu_ab = Some(crate::zeit::hundertstel());
        }
    }
}

/// Z129: Finger `nr` (0 oder 1) setzt auf, bewegt sich oder geht weg; Lage im
/// Fenster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finger {
    pub nr: usize,
    pub was: FingerArt,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FingerArt {
    Auf,
    Bewegt,
    Zu,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Maus {
    pub x: i32,
    pub y: i32,
    pub tasten: u32,
}

pub struct Welt {
    pub w: i32,
    pub h: i32,
    /// links, oben, rechts, unten (inklusiv, Funktion 48.5).
    pub arbeitsflaeche: (i32, i32, i32, i32),
    pub skin: Skin,
    pub farben: [u32; 10],
    /// Index = Slot; 0 unbenutzt, 1 = IDLE.
    pub slots: Vec<Option<FadenZ>>,
    /// Slots mit Fenster, unten → oben.
    pub stapel: Vec<usize>,
    pub maus: Maus,
    /// Gedrückter Knopf: (Slot, Kennung, Tasten, Rechteck im Fenster beim
    /// Drücken). Q2.3: Beim Loslassen zählt dieses Rechteck – nicht die
    /// Knopfliste von jetzt: zeichnete das Programm dazwischen neu (12.1
    /// löscht seine Knöpfe), ging der Klick verloren (Taskleiste beim
    /// schnellen Auf und Zu des Startmenüs: 18 von 20 Tipps kamen an).
    pub(crate) druck: Option<(usize, u32, u32, (i32, i32, i32, i32))>,
    /// Slot des Menüs, dem der laufende Druck allein gilt (siehe
    /// [`Welt::neben_klappe`]).
    nur_klappe: Option<usize>,
    /// Letzter Tipp (Zeit), solange noch kein Fenster darauf neu gezeichnet hat,
    /// und die gesammelten Zeiten – nur mit [`MESSEN`]
    tipp_um: Option<u64>,
    dauern: Vec<Dauer>,
    pub hintergrund: u32,
    pub hintergrund_bild: Option<Puffer>,
    /// Hintergrundbild (Funktion 15): Grösse, Daten BGR, Modus 1 kacheln / 2 strecken.
    pub hg_groesse: (u32, u32),
    pub hg_daten: Vec<u8>,
    pub hg_modus: u32,
    /// Zuletzt neu gezeichneter Hintergrundbereich (15.8).
    pub hg_zuletzt: Clip,
    /// Geänderte Bildschirmbereiche seit dem letzten Zusammensetzen.
    pub schmutz: Vec<Clip>,
    /// Z75: zählt jede Änderung am Bild (läuft über) – für Mitleser, die
    /// `schmutz` nicht leeren dürfen ([`crate::sys::mitlesen`]).
    pub aenderungen: u32,
    /// Faden, dessen Textfeld den Eingabefokus hat (Bildschirmtastatur, D8).
    pub textfokus: Option<u32>,
    /// S1: Faden, der bei jeder Änderung der Fensterliste sofort ein
    /// Neuzeichnen-Ereignis bekommt (Taskleiste; vorher fragte sie alle
    /// 500 ms ab – der Eintrag kam eine halbe Sekunde nach dem Fenster).
    pub listen_beobachter: Option<u32>,
    /// Lage des fokussierten Textfelds (Bildschirm) – Tastatur weicht aus.
    pub textfeld: Option<Clip>,
    /// Bildschirmtastatur von Hand ein/aus (None = automatisch nach Fokus).
    pub tastatur_manuell: Option<bool>,
    /// Touchpad-Modus: Zeiger sichtbar, Finger bewegt ihn relativ.
    pub touchpad: bool,
    /// Z81: Knopf unter dem Finger, leuchtet kurz auf.
    leuchten: Option<Leuchten>,
    /// Z100: Der Finger zieht vom linken Rand herein: (y, Weg)
    zurueckgeste: Option<(i32, i32)>,
    /// Z81: Fenster, das gerade erscheint.
    einblenden: Option<Einblenden>,
    /// Z81: alte Bilder, die gerade verschwinden ([`crate::abgang`]).
    pub(crate) abgaenge: Vec<crate::abgang::Abgang>,
    /// Geladene Zeiger (37.4): Index + 1 = Griff; (Besitzer-TID, Bild).
    pub zeiger: Vec<Option<(u32, crate::zeiger::Zeigerbild)>>,
    pub pfeil: crate::zeiger::Zeigerbild,
}

/// S1: Zeitpunkt der letzten Änderung der Fensterliste (ms seit Start,
/// ungerade = gesetzt); die Taskleiste misst damit, wie spät ihr Eintrag
/// kommt. 32 Bit (RISC-V-32 ohne 64-Bit-Atomics).
pub static LISTE_GEAENDERT_MS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Zählt, wenn sich etwas ändert, wovon das Zeichnen in ein Fenster abhängt
/// (Lage, Grösse, Bild, Stil, Ebene, Skin) – für [`crate::pinsel`].
static LAGE_STAND: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

pub(crate) fn lage_stand() -> u32 {
    LAGE_STAND.load(core::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn lage_neu() {
    LAGE_STAND.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

static WELT: Mutex<Option<Welt>> = Mutex::new(None);
static WECKER: Condvar = Condvar::new();

/// Solange ein Faden malt, hält er die Sperre seines Fensterbilds. Fragt er
/// dabei die Fensterwelt, wartet er womöglich auf jemanden, der mit der Welt
/// in der Hand auf dieses Bild wartet: Beide stehen für immer. Am Gerät ist
/// das sehr selten, darum fällt es hier jedes Mal auf (Tests am PC).
#[cfg(not(target_os = "espidf"))]
pub(crate) struct Malt(());

#[cfg(not(target_os = "espidf"))]
thread_local! {
    static MALT: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

#[cfg(not(target_os = "espidf"))]
impl Malt {
    pub(crate) fn neu() -> Malt {
        MALT.set(true);
        Malt(())
    }
}

#[cfg(not(target_os = "espidf"))]
impl Drop for Malt {
    fn drop(&mut self) {
        MALT.set(false);
    }
}

pub(crate) fn welt() -> MutexGuard<'static, Option<Welt>> {
    use core::sync::atomic::Ordering::Relaxed;
    #[cfg(not(target_os = "espidf"))]
    assert!(!MALT.get() || std::thread::panicking(), "beim Malen nach der Fensterwelt gefragt");
    if !MESSEN.load(Relaxed) {
        return WELT.lock().unwrap_or_else(|e| e.into_inner());
    }
    let ich = crate::prozess::eigene_tid().unwrap_or(0);
    let (halter, t0) = (HALTER.load(Relaxed), crate::zeit::nanos());
    let g = WELT.lock().unwrap_or_else(|e| e.into_inner());
    let us = (crate::zeit::nanos().saturating_sub(t0) / 1000) as u32;
    HALTER.store(ich, Relaxed);
    if us >= 1000 {
        let mut l = GEWARTET.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = l.iter_mut().find(|w| w.2 == 0 || (w.0, w.1) == (ich, halter)) {
            *w = (ich, halter, w.2 + 1, w.3 + us, w.4.max(us));
        }
    }
    g
}

/// Wer hat die Fensterwelt zuletzt gesperrt (Faden, 0 = Bildausgabe), und wer
/// hat auf wen gewartet: (Faden, Halter, Zahl, Summe, längstens in µs). Nur
/// mit [`MESSEN`].
static HALTER: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static GEWARTET: Mutex<[(u32, u32, u32, u32, u32); 48]> = Mutex::new([(0, 0, 0, 0, 0); 48]);

/// Zeilen „wer wartet auf wen“, danach von vorn.
pub fn gewartet_nehmen() -> Vec<String> {
    crate::prozess::ins_programm(crate::prozess::kern_abschnitt(|| {
        let l = core::mem::replace(&mut *GEWARTET.lock().unwrap_or_else(|e| e.into_inner()), [(0, 0, 0, 0, 0); 48]);
        mit_welt(|w| {
            let name = |t: u32| w.slots.iter().flatten().find(|f| f.tid == t).map_or_else(|| if t == 0 { "Ausgabe".to_string() } else { format!("Faden {t}") }, |f| f.name.clone());
            l.iter().filter(|w| w.2 > 0).map(|&(a, b, n, us, max)| format!("{} auf {}: {n}x, {} ms, längstens {} ms", name(a), name(b), us / 1000, max / 1000)).collect()
        })
    }))
}

/// Zeiten je Fenster sammeln (Autopilot `!zeiten`): wie lange ein Neuzeichnen
/// dauert und wie lange ein Tipp braucht, bis ein Fenster darauf fertig ist.
pub static MESSEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Z122: zählt jeden Druck und jedes Loslassen, egal wo – woran die
/// Taskleiste merkt, dass eine Weile niemand etwas tut.
pub static BERUEHRT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Gesammelte Zeiten einer Art (µs).
pub struct Dauer {
    name: String,
    /// "ganz", "teil", "tipp"; Programmstart bis zum Beginn des ersten
    /// Bildes ("anlauf") und bis es fertig ist ("start")
    art: &'static str,
    n: u32,
    summe: u64,
    max: u32,
}

/// Zeilen „Name Art: n-mal, Mittel, längstes“, danach von vorn.
pub fn zeiten_nehmen() -> Vec<String> {
    crate::prozess::ins_programm(crate::prozess::kern_abschnitt(|| {
        mit_welt(|w| core::mem::take(&mut w.dauern).iter().map(|d| format!("{} {}: {}x, im Mittel {} ms, längstens {} ms", d.name, d.art, d.n, d.summe / u64::from(d.n.max(1)) / 1000, d.max / 1000)).collect())
    }))
}

impl Welt {
    /// Fenster in Slot `s` ist fertig neu gezeichnet (Beginn `ab`).
    pub(crate) fn dauer_merken(&mut self, s: usize, ab: Option<u64>, teil: bool, jetzt: u64) {
        if !MESSEN.load(core::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let Some(name) = self.slots[s].as_ref().map(|f| f.name.clone()) else { return };
        let tipp = self.tipp_um.take().map(|t| ("tipp", t, jetzt));
        let geboren = self.slots[s].as_mut().filter(|f| f.fenster.is_some()).and_then(|f| f.geboren.take());
        let start = geboren.into_iter().flat_map(|g| [("anlauf", g, ab.unwrap_or(jetzt)), ("start", g, jetzt)]);
        for (art, t, bis) in ab.map(|t| (if teil { "teil" } else { "ganz" }, t, jetzt)).into_iter().chain(tipp).chain(start) {
            let us = (bis.saturating_sub(t) / 1000) as u32;
            if let Some(d) = self.dauern.iter_mut().find(|d| d.name == name && d.art == art) {
                (d.n, d.summe, d.max) = (d.n + 1, d.summe + u64::from(us), d.max.max(us));
            } else if self.dauern.len() < 64 {
                self.dauern.push(Dauer { name: name.clone(), art, n: 1, summe: u64::from(us), max: us });
            }
        }
    }
}

/// M6 (Speicherwacht): Bytes aller Fensterpuffer und Zahl der Fenster.
pub fn fensterpuffer() -> (usize, usize) {
    mit_welt(|w| {
        w.slots.iter().flatten().filter_map(|f| f.fenster.as_ref()).fold((0, 0), |(b, n), f| (b + (f.w * f.h) as usize * 2, n + 1))
    })
}

/// Führt `f` mit der Welt aus (legt sie bei Bedarf mit 640×360 an).
pub fn mit_welt<R>(f: impl FnOnce(&mut Welt) -> R) -> R {
    let mut g = welt();
    let w = g.get_or_insert_with(|| Welt::neu(640, 360));
    f(w)
}

/// Z81: Bildschirm-Mitte des Knopfs `id` im obersten Fenster des Programms
/// `name`; None, wenn er gerade nicht da ist (Tests, Autopilot).
pub fn knopf_mitte(name: &str, id: u32) -> Option<(i32, i32)> {
    let pids: Vec<u32> = crate::prozess::liste().iter().filter(|p| p.name == name && !p.endet).map(|p| p.pid).collect();
    mit_welt(|w| {
        w.stapel.iter().rev().find_map(|s| {
            let fz = w.slots.get(*s)?.as_ref()?;
            let f = fz.fenster.as_ref().filter(|f| pids.contains(&fz.pid) && !f.minimiert)?;
            let k = f.knoepfe.iter().find(|k| !k.system && k.id == id)?;
            Some((f.x + k.x + k.w / 2, f.y + k.y + k.h / 2))
        })
    })
}

/// ESP32-OS (Z85): Druck auf den Knopf `id` des Programms `name`, auch wenn
/// sein Fenster minimiert ist (Glas-Insel: Pause, nächster Titel). false ohne
/// Fenster.
pub fn knopf_druecken(name: &str, id: u32) -> bool {
    knopf_schicken(id, |_, f| f.name == name)
}

/// Wie [`knopf_druecken`] für das Fenster in `slot` (Z86: Schliessen aus der
/// App-Übersicht).
pub fn knopf_druecken_in(slot: usize, id: u32) -> bool {
    knopf_schicken(id, |s, _| s == slot)
}

fn knopf_schicken(id: u32, welcher: impl Fn(usize, &FadenZ) -> bool) -> bool {
    let da = crate::prozess::kern_abschnitt(|| {
        mit_welt(|w| {
            let Some(f) = w.slots.iter_mut().enumerate().filter_map(|(i, f)| Some((i, f.as_mut()?))).find(|(i, f)| f.fenster.is_some() && welcher(*i, f)).map(|f| f.1) else { return false };
            f.knopf_melden(id << 8);
            true
        })
    });
    wecken();
    da
}

/// Z154: Schliesst sich das Fenster gerade (Kreuz vor weniger als 2 s, keine
/// Rückfrage offen)? Es nach vorn zu holen zeigte nur noch sein Ende.
pub fn schliesst(slot: usize) -> bool {
    crate::prozess::kern_abschnitt(|| {
        mit_welt(|w| {
            let Some(f) = w.slots.get(slot).and_then(|f| f.as_ref()) else { return true };
            f.zu_ab.is_some_and(|t| crate::zeit::hundertstel().wrapping_sub(t) < 200) && !w.slots.iter().flatten().any(|g| g.pid == f.pid && g.rueckfrage && g.fenster.is_some())
        })
    })
}

/// Z154: Hatte das Programm `pid` noch kein Fenster (es startet erst)?
pub fn noch_ohne_fenster(pid: u32) -> bool {
    crate::prozess::kern_abschnitt(|| mit_welt(|w| w.slots.iter().flatten().filter(|f| f.pid == pid).all(|f| f.fenster.is_none() && f.zu_ab.is_none())))
}

/// Z81: Die Fenster des Programms `pid` neu zeichnen lassen (Ereignis 1).
pub fn neu_zeichnen(pid: u32) {
    crate::prozess::kern_abschnitt(|| {
        mit_welt(|w| {
            for f in w.slots.iter_mut().flatten().filter(|f| f.pid == pid) {
                f.redraw = true;
            }
        });
    });
    wecken();
}

/// Weckt alle wartenden Fäden (neues Ereignis, Beenden).
pub fn wecken() {
    // Die Bedingungsvariable legt ihren Zustand beim ersten Gebrauch an –
    // immer im System-Heap, nie in dem eines Programms.
    crate::prozess::kern_abschnitt(|| WECKER.notify_all());
}

/// Wartet bis zu `ms` auf eine Änderung (gibt die Sperre frei).
pub(crate) fn schlafen(g: MutexGuard<'static, Option<Welt>>, ms: u64) -> MutexGuard<'static, Option<Welt>> {
    WECKER
        .wait_timeout(g, std::time::Duration::from_millis(ms))
        .unwrap_or_else(|e| e.into_inner())
        .0
}

/// Bildschirmgrösse (logische Auflösung) festlegen; leert die Welt nicht.
pub fn bildschirm(w: i32, h: i32) {
    mit_welt(|x| {
        x.w = w;
        x.h = h;
        x.arbeitsflaeche = (0, 0, w - 1, h - 1);
        x.alles();
    });
}

impl Welt {
    pub fn neu(w: i32, h: i32) -> Welt {
        let mut slots = Vec::new();
        slots.resize_with(2, || None);
        Welt {
            w,
            h,
            arbeitsflaeche: (0, 0, w - 1, h - 1),
            skin: Skin::default(),
            farben: STANDARDFARBEN,
            slots,
            stapel: Vec::new(),
            maus: Maus::default(),
            druck: None,
            nur_klappe: None,
            hintergrund: 0x3A6EA5,
            hintergrund_bild: None,
            hg_groesse: (0, 0),
            hg_daten: Vec::new(),
            hg_modus: 2,
            hg_zuletzt: crate::grafik::LEER,
            schmutz: vec![Clip { x0: 0, y0: 0, x1: w, y1: h }],
            aenderungen: 0,
            textfokus: None,
            listen_beobachter: None,
            textfeld: None,
            tastatur_manuell: None,
            touchpad: false,
            leuchten: None,
            zurueckgeste: None,
            einblenden: None,
            abgaenge: Vec::new(),
            tipp_um: None,
            dauern: Vec::new(),
            zeiger: Vec::new(),
            pfeil: crate::zeiger::pfeil(),
        }
    }

    /// S1: Fensterliste geändert (Fenster neu, zu, aktiv, minimiert, Titel):
    /// den Beobachter (Taskleiste) sofort neu zeichnen lassen.
    pub fn liste_geaendert(&mut self) {
        // S1-Messung: Zeitpunkt (ms) für die Taskleiste
        LISTE_GEAENDERT_MS.store((crate::zeit::nanos() / 1_000_000) as u32 | 1, core::sync::atomic::Ordering::Relaxed);
        if let Some(t) = self.listen_beobachter
            && let Some(fz) = self.faden(t)
        {
            fz.redraw = true;
            wecken();
        }
    }

    /// Ganzen Bildschirm neu zusammensetzen.
    pub fn alles(&mut self) {
        self.aenderungen = self.aenderungen.wrapping_add(1);
        self.schmutz.clear();
        self.schmutz.push(Clip { x0: 0, y0: 0, x1: self.w, y1: self.h });
    }

    /// Bereich (Bildschirmkoordinaten) als geändert merken.
    pub fn markiere(&mut self, c: Clip) {
        let c = c.schnitt(Clip { x0: 0, y0: 0, x1: self.w, y1: self.h });
        if c.leer() {
            return;
        }
        // auch wenn der Bereich schon ansteht: der Inhalt ist neu
        self.aenderungen = self.aenderungen.wrapping_add(1);
        if self.schmutz.iter().any(|s| s.schnitt(c) == c) {
            return;
        }
        self.schmutz.push(c);
        // Viele kleine Bereiche zu einem zusammenfassen
        if self.schmutz.len() > 16 {
            let u = self.schmutz.iter().fold(crate::grafik::LEER, |a, &b| a.vereinigung(b));
            self.schmutz.clear();
            self.schmutz.push(u);
        }
    }

    /// Bildschirmrechteck des Fensters in Slot `s` (leer ohne Fenster).
    pub fn fenster_rechteck(&self, s: usize) -> Clip {
        match self.slots.get(s).and_then(|f| f.as_ref()).and_then(|f| f.fenster.as_ref()) {
            Some(f) if !f.minimiert => Clip { x0: f.x, y0: f.y, x1: f.x + f.w, y1: f.y + f.h },
            _ => crate::grafik::LEER,
        }
    }

    /// Z81: wie [`Welt::fenster_rechteck`], samt Schatten.
    pub fn fenster_huelle(&self, s: usize) -> Clip {
        let c = self.fenster_rechteck(s);
        let rund = self.slots.get(s).and_then(|f| f.as_ref()).and_then(|f| f.fenster.as_ref()).is_some_and(|f| f.umriss(self.w) != Umriss::default());
        if c.leer() || !rund {
            return c;
        }
        Clip { x0: c.x0 - SCHATTEN, y0: c.y0 - SCHATTEN + SCHATTEN_VERSATZ, x1: c.x1 + SCHATTEN, y1: c.y1 + SCHATTEN + SCHATTEN_VERSATZ }
    }

    /// Q2.2: Fenster, deren Programm gerade neu zeichnet (12.1 ohne 12.2,
    /// höchstens [`NEUZEICHNEN_HALTEN_NS`] lang – ein Programm, das 12.2
    /// vergisst, hält den Schirm so nicht an).
    pub fn in_arbeit(&mut self, jetzt_ns: u64) -> Vec<Clip> {
        /// längere Pause zwischen zwei Bildern: das Halten beginnt neu
        const HALTEN_LUECKE_NS: u64 = 50_000_000;
        let mut aus = Vec::new();
        for s in 0..self.slots.len() {
            let Some(f) = self.slots[s].as_mut() else { continue };
            let zeichnet = f.neuzeichnen_seit.is_some_and(|t| jetzt_ns.saturating_sub(t) < NEUZEICHNEN_HALTEN_NS);
            // (ein Fenster, das noch gar nicht zu sehen ist, hält nichts auf:
            // darunter schliesst sich etwa gerade das Startmenü)
            if !zeichnet || self.einblenden.is_some_and(|e| e.slot == s && e.seit.is_none()) {
                f.gehalten_seit = None;
                continue;
            }
            let seit = match f.gehalten_seit {
                Some((b, zuletzt)) if jetzt_ns.saturating_sub(zuletzt) <= HALTEN_LUECKE_NS => b,
                _ => jetzt_ns,
            };
            f.gehalten_seit = Some((seit, jetzt_ns));
            if jetzt_ns.saturating_sub(seit) >= NEUZEICHNEN_HALTEN_NS {
                // lange genug gehalten: dieses Bild zeigt den Stand
                f.gehalten_seit = None;
                continue;
            }
            let r = self.fenster_rechteck(s);
            if !r.leer() {
                aus.push(r);
            }
        }
        aus
    }

    /// Fenster in Slot `s` als geändert merken.
    pub fn markiere_fenster(&mut self, s: usize) {
        if self.noch_unsichtbar(s) {
            return;
        }
        let r = self.fenster_huelle(s);
        self.markiere(r);
    }

    /// Geänderte Bereiche abholen (und vergessen).
    pub fn schmutz_holen(&mut self) -> Vec<Clip> {
        std::mem::take(&mut self.schmutz)
    }

    pub fn slot_von(&self, tid: u32) -> Option<usize> {
        self.slots.iter().position(|s| s.as_ref().is_some_and(|f| f.tid == tid))
    }

    pub fn faden(&mut self, tid: u32) -> Option<&mut FadenZ> {
        let s = self.slot_von(tid)?;
        self.slots[s].as_mut()
    }

    /// Titelschrift des Skins (im dunklen Design umgerechnet).
    pub fn titel_farbe(&self) -> u32 {
        if crate::dunkel::AN.load(std::sync::atomic::Ordering::Relaxed) { crate::dunkel::farbe(self.farben[4]) } else { self.farben[4] }
    }

    /// Slot des aktiven Fensters: ein Fenster der Ebene 2 (Sperrbildschirm,
    /// Z51) hat immer Vorrang; sonst das oberste normale (Ebene 0), nicht
    /// minimierte Fenster; gibt es keines, das oberste überhaupt.
    pub fn aktiv(&self) -> Option<usize> {
        let sichtbar = |s: usize, nur_normal: bool| {
            self.slots[s].as_ref().and_then(|f| f.fenster.as_ref()).is_some_and(|f| !f.minimiert && (!nur_normal || f.ebene == 0))
        };
        let sperre = |s: usize| self.slots[s].as_ref().and_then(|f| f.fenster.as_ref()).is_some_and(|f| !f.minimiert && f.ebene >= 2);
        self.stapel
            .iter()
            .rev()
            .copied()
            .find(|&s| sperre(s))
            .or_else(|| self.stapel.iter().rev().copied().find(|&s| sichtbar(s, true)))
            .or_else(|| self.stapel.iter().rev().copied().find(|&s| sichtbar(s, false)))
    }

    pub(crate) fn ebene_von(&self, s: usize) -> i32 {
        self.slots[s].as_ref().and_then(|f| f.fenster.as_ref()).map_or(0, |f| f.ebene)
    }

    /// Fenster in Slot `s` an die richtige Stelle seiner Ebene (oben in ihr).
    fn einreihen(&mut self, s: usize) {
        self.stapel.retain(|&x| x != s);
        let e = self.ebene_von(s);
        // Die Taskleiste liegt in ihrer Ebene immer unten: ein Tipp auf sie
        // verdeckte sonst die Glas-Insel (Z85). Im alten Stil wie bisher
        let unten = !crate::thema::oldschool() && self.slots[s].as_ref().is_some_and(|f| f.name == "@taskbar");
        let davor = |x: i32| if unten { x >= e } else { x > e };
        let pos = self.stapel.iter().position(|&x| davor(self.ebene_von(x))).unwrap_or(self.stapel.len());
        self.stapel.insert(pos, s);
    }

    /// Funktion 18.25.2: Ebene setzen.
    pub fn ebene_setzen(&mut self, s: usize, ebene: i32) -> bool {
        let alt_aktiv = self.aktiv();
        let Some(f) = self.slots.get_mut(s).and_then(|f| f.as_mut()).and_then(|f| f.fenster.as_mut()) else { return false };
        // −2 Desktop, 0 normal, 1 oben (Taskleiste, Tastatur), 2 Sperre
        let alt = f.ebene;
        f.ebene = ebene.clamp(-2, 2);
        lage_neu();
        f.immer_oben = f.ebene >= 1;
        // Review Z53: dunkles Design gilt nur auf Ebene 0 – wer die Ebene
        // nach dem ersten Zeichnen wechselt (Taskleiste, Sperre), zeichnet
        // neu, sonst bliebe das erste Bild falsch umgefärbt
        if (alt == 0) != (f.ebene == 0) {
            if let Some(fz) = self.slots[s].as_mut() {
                fz.redraw = true;
            }
        }
        self.einreihen(s);
        self.markiere_fenster(s);
        let neu_aktiv = self.aktiv();
        if alt_aktiv != neu_aktiv {
            for a in [alt_aktiv, neu_aktiv].into_iter().flatten() {
                self.kopf_neu(a);
                self.markiere_fenster(a);
            }
        }
        true
    }

    pub fn faden_neu(&mut self, tid: u32, pid: u32, name: &str) {
        let z = FadenZ {
            tid,
            pid,
            name: name.into(),
            maske: 7,
            redraw: true,
            tasten: VecDeque::new(),
            gedrueckte_knoepfe: VecDeque::new(),
            neuzeichnen_seit: None,
            zurueck: 0,
            innenrand: (0, 0, 0, 0),
            rueckfrage: false,
            klappe: false,
            zu_ab: None,
            finger_selbst: false,
            finger: VecDeque::new(),
            geboren: MESSEN.load(core::sync::atomic::Ordering::Relaxed).then(crate::zeit::nanos),
            teilweise: false,
            gehalten_seit: None,
            rollt: (false, false),
            schwung: false,
            knopf_um: None,
            uebergang: 0,
            maus_ev: false,
            maus_ereignisse: 0,
            druck_lage: None,
            hg_ev: false,
            ipc_ev: false,
            netz_ev: false,
            tasten_modus: 0,
            scroll: (0, 0),
            scroll_px: (0, 0),
            px_rollen: false,
            wisch_nr: 0,
            zoom: (1000, 0, 0),
            wartet: false,
            hell: false,
            fenster: None,
        };
        match self.slots.iter().skip(2).position(Option::is_none) {
            Some(i) => self.slots[i + 2] = Some(z),
            None => self.slots.push(Some(z)),
        }
    }

    pub fn faden_weg(&mut self, tid: u32) {
        crate::glas::faden_weg(tid);
        self.fokus_weg(tid);
        if let Some(s) = self.slot_von(tid) {
            let alt_aktiv = self.aktiv();
            self.markiere_fenster(s);
            let faden = self.slots[s].take();
            let hatte_fenster = faden.as_ref().is_some_and(|f| f.fenster.is_some());
            if let Some((name, f)) = faden.and_then(|f| f.fenster.map(|w| (f.name, w))) {
                self.abgang_schliessen(s, &name, f);
            }
            if self.listen_beobachter == Some(tid) {
                self.listen_beobachter = None;
            }
            self.nach_fenster_weg(s, hatte_fenster, alt_aktiv);
        }
    }

    /// Fenster des Fadens `tid` sofort vom Schirm (und aus der Taskleiste)
    /// nehmen; der Faden läuft weiter (ESP32-OS-Erweiterung). Extremtest
    /// 7.12.: der Browser speicherte nach dem Schliessen noch bis zu 4,7 s
    /// Verlauf und Cookies – so lange stand sein Fenster und fing die
    /// nächsten Tipps ab, die dem Fenster dahinter galten.
    pub fn fenster_entfernen(&mut self, tid: u32) {
        let Some(s) = self.slot_von(tid) else { return };
        if !self.slots[s].as_ref().is_some_and(|f| f.fenster.is_some()) {
            return;
        }
        self.fokus_weg(tid);
        let alt_aktiv = self.aktiv();
        self.markiere_fenster(s);
        if let Some((name, f)) = self.slots[s].as_mut().and_then(|f| Some((f.name.clone(), f.fenster.take()?))) {
            self.abgang_schliessen(s, &name, f);
        }
        let beobachter = self.listen_beobachter == Some(tid);
        self.nach_fenster_weg(s, !beobachter, alt_aktiv);
    }

    /// Zeiger (Touchpad) und Textfokus eines Fadens freigeben.
    fn fokus_weg(&mut self, tid: u32) {
        if self.touchpad && self.zeiger.iter().flatten().any(|(t, _)| *t == tid) {
            let r = self.zeiger_rechteck();
            self.markiere(r);
        }
        for z in self.zeiger.iter_mut() {
            if z.as_ref().is_some_and(|(t, _)| *t == tid) {
                *z = None;
            }
        }
        if self.textfokus == Some(tid) {
            self.textfokus = None;
            self.textfeld = None;
            self.tastatur_manuell = None;
        }
    }

    /// Nach dem Entfernen des Fensters in Slot `s`: Stapel, Taskleiste,
    /// gehaltener Druck, neues aktives Fenster.
    fn nach_fenster_weg(&mut self, s: usize, liste_melden: bool, alt_aktiv: Option<usize>) {
        self.stapel.retain(|&x| x != s);
        if liste_melden {
            self.liste_geaendert();
        }
        if self.druck.is_some_and(|d| d.0 == s) {
            self.druck = None;
        }
        if alt_aktiv == Some(s)
            && let Some(n) = self.aktiv()
        {
            self.kopf_neu(n);
            self.markiere_fenster(n);
        }
    }

    /// Fenster nach oben holen (innerhalb seiner Ebene) und – bei Ebene 0 –
    /// aktivieren. Minimierte Fenster werden wiederhergestellt.
    pub fn aktivieren(&mut self, s: usize) {
        self.aktivieren_mit(s, true);
    }

    /// `zeichnen` = Rahmen und Kopf von `s` neu zeichnen; nicht nötig bei
    /// einem neuen Fenster, das gleich ganz gezeichnet wird.
    pub fn aktivieren_mit(&mut self, s: usize, zeichnen: bool) {
        let alt = self.aktiv();
        let vorher = self.stapel.iter().position(|&x| x == s);
        // Wiederhergestellt (war minimiert): immer neu zusammensetzen – auch
        // wenn es schon oben lag und das aktive Fenster gleich bleibt
        // (Fenster der Ebene ≥ 1 wie die Bildschirmtastatur werden nie aktiv).
        let mut war_minimiert = false;
        if let Some(f) = self.slots[s].as_mut().and_then(|f| f.fenster.as_mut())
            && f.minimiert
        {
            f.minimiert = false;
            war_minimiert = true;
        }
        self.einreihen(s);
        // Lag es schon, wo es hingehört? (Nicht „ganz oben“: dort liegt immer
        // die Taskleiste – jeder Tipp zeichnete sonst Titel und Leiste neu.)
        let war_oben = vorher.is_some() && self.stapel.iter().position(|&x| x == s) == vorher;
        let neu = self.aktiv();
        if alt != neu || war_minimiert || !war_oben {
            self.liste_geaendert();
        }
        if alt != neu {
            if let Some(a) = alt {
                self.kopf_neu(a);
                self.markiere_fenster(a);
            }
        }
        if war_minimiert {
            self.einblenden_beginnen(s, crate::zeit::nanos());
        }
        if !war_oben || alt != neu || war_minimiert {
            if zeichnen {
                self.kopf_neu(s);
            }
            self.markiere_fenster(s);
        }
    }

    /// Z116: Offene Rückfrage des Programms, dem das Fenster in Slot `s`
    /// gehört (None: keine, oder `s` ist selbst eine; Stil „KolibriOS“ wie dort).
    /// Ein Menü über der Frage gehört zu ihr: „Einfügen“ in ihrem Textfeld.
    fn frage_vor(&self, s: usize) -> Option<usize> {
        let f = self.slots.get(s)?.as_ref().filter(|f| !f.rueckfrage && !crate::thema::oldschool())?;
        let i = self.stapel.iter().rposition(|&i| i != s && self.slots.get(i).and_then(|g| g.as_ref()).is_some_and(|g| g.pid == f.pid && g.rueckfrage && g.fenster.is_some()))?;
        (!f.klappe || !self.stapel[i..].contains(&s)).then_some(self.stapel[i])
    }

    /// Z153: Wartet irgendein Programm auf die Antwort einer Rückfrage?
    pub fn frage_offen(&self) -> bool {
        self.slots.iter().flatten().any(|f| f.rueckfrage && f.fenster.is_some())
    }

    /// Z125: Das oberste offene Menü: seine Stelle im Stapel.
    fn klappe_oben(&self) -> Option<usize> {
        self.stapel.iter().rposition(|&s| {
            self.slots.get(s).and_then(|f| f.as_ref()).is_some_and(|f| f.klappe && f.fenster.as_ref().is_some_and(|f| !f.minimiert))
        })
    }

    /// Z81: Das Fenster in Slot `s` erscheint (neu oder aus der Taskleiste
    /// zurück). Dienste, die immer da sind (Schreibtisch, Taskleiste,
    /// Tastatur, Sperre), blenden nicht.
    pub fn einblenden_beginnen(&mut self, s: usize, jetzt: u64) {
        self.einblenden_ende();
        if !BEWEGUNG.load(core::sync::atomic::Ordering::Relaxed) || crate::thema::oldschool() {
            return;
        }
        let Some(fz) = self.slots.get(s).and_then(|f| f.as_ref()) else { return };
        let Some(f) = fz.fenster.as_ref() else { return };
        if !matches!(f.stil, 3 | 4) && !matches!(fz.name.as_str(), "@menu" | "@schnell" | "@ordner" | "@notify" | "@suche" | "@insel") {
            return;
        }
        // (zu sehen ist erst etwas, wenn es beginnt: `einblenden_takt`)
        self.einblenden = Some(Einblenden { slot: s, angelegt: jetzt, seit: None, anteil: 0, stufen: 0 });
    }

    /// Erscheint das Fenster in Slot `s` gerade?
    pub(crate) fn einblenden_laeuft(&self, s: usize) -> bool {
        self.einblenden.is_some_and(|e| e.slot == s)
    }

    /// Wartet das Fenster in Slot `s` noch darauf, zu erscheinen?
    pub(crate) fn noch_unsichtbar(&self, s: usize) -> bool {
        self.einblenden.is_some_and(|e| e.slot == s && e.seit.is_none())
    }

    fn einblenden_ende(&mut self) {
        self.einblenden_markieren();
        self.einblenden = None;
    }

    fn einblenden_markieren(&mut self) {
        if let Some(e) = self.einblenden
            && self.slots.get(e.slot).and_then(|f| f.as_ref()).is_some_and(|f| f.fenster.is_some())
        {
            let mut r = self.fenster_huelle(e.slot);
            r.y1 += EINBLENDEN_WEG;
            self.markiere(r);
        }
    }

    /// Z81: Einblenden weiterführen (vor jedem Bild).
    pub fn einblenden_takt(&mut self, jetzt: u64) {
        let Some(e) = self.einblenden else { return };
        let Some(fz) = self.slots.get(e.slot).and_then(|f| f.as_ref()).filter(|f| f.fenster.is_some()) else {
            self.einblenden = None;
            return;
        };
        let seit = match e.seit {
            Some(t) => t,
            None if fz.neuzeichnen_seit.is_some() && jetzt.saturating_sub(e.angelegt) < EINBLENDEN_WARTEN_NS => return,
            None => jetzt,
        };
        let t = jetzt.saturating_sub(seit);
        if t >= EINBLENDEN_NS {
            EINBLENDEN_MESSUNG.store(e.stufen << 16 | (t / 1_000_000).min(0xFFFF) as u32, core::sync::atomic::Ordering::Relaxed);
            return self.einblenden_ende();
        }
        // schnell anfangen, sanft ankommen
        let rest = ((EINBLENDEN_NS - t) * 1000 / EINBLENDEN_NS) as i32;
        let anteil = crate::abgang::stufe((32 - 24 * rest / 1000 * rest / 1000).clamp(8, 31), self.fenster_huelle(e.slot));
        if e.seit.is_none() || anteil != e.anteil {
            self.einblenden = Some(Einblenden { seit: Some(seit), anteil, stufen: e.stufen + 1, ..e });
            self.einblenden_markieren();
        }
    }

    /// Allen Programmen mit Fenster ein Neuzeichnen-Ereignis schicken (z. B.
    /// nach dem Wechsel der Sprache oder des Hintergrunds).
    pub fn alle_neu_zeichnen(&mut self) {
        for fz in self.slots.iter_mut().flatten() {
            if fz.fenster.is_some() {
                fz.redraw = true;
            }
        }
        wecken();
    }

    /// Kopf (Titelleiste) eines Fensters neu zeichnen (aktiv/inaktiv).
    pub fn kopf_neu(&mut self, s: usize) {
        self.rahmen_neu(s);
    }

    /// Nur den Kopf neu zeichnen (neuer Titel).
    pub fn titel_neu(&mut self, s: usize) {
        let aktiv = self.aktiv() == Some(s);
        let skin = self.skin.clone();
        let titel_farbe = self.titel_farbe();
        if let Some(f) = self.slots[s].as_mut().and_then(|f| f.fenster.as_mut())
            && matches!(f.stil, 3 | 4)
        {
            let frei = if let Some(mut p) = f.bild_frei() {
                kopf_zeichnen(f, &mut p, &skin, aktiv, titel_farbe);
                true
            } else {
                false
            };
            f.rahmen_offen |= !frei;
        }
    }

    /// Rahmen und Kopf eines Skin-Fensters neu zeichnen (Programminhalt bleibt).
    pub fn rahmen_neu(&mut self, s: usize) {
        let aktiv = self.aktiv() == Some(s);
        let skin = self.skin.clone();
        let titel_farbe = self.titel_farbe();
        let w = self.w;
        if let Some(f) = self.slots[s].as_mut().and_then(|f| f.fenster.as_mut())
            && matches!(f.stil, 3 | 4)
        {
            f.umriss_rahmen = f.umriss(w);
            // (zeichnet sein Programm gerade, holt es den Rahmen gleich nach)
            let frei = if let Some(mut p) = f.bild_frei() {
                rahmen_zeichnen(f, &mut p, &skin, aktiv);
                kopf_zeichnen(f, &mut p, &skin, aktiv, titel_farbe);
                true
            } else {
                false
            };
            f.rahmen_offen |= !frei;
        }
    }

    /// Das Programm in Slot `s` hat fertig gezeichnet: Rahmen nachholen, der
    /// inzwischen neu sollte.
    pub(crate) fn rahmen_nachholen(&mut self, s: usize) {
        if let Some(f) = self.slots[s].as_mut().and_then(|f| f.fenster.as_mut())
            && core::mem::take(&mut f.rahmen_offen)
        {
            self.rahmen_neu(s);
            self.markiere_fenster(s);
        }
    }

    /// Oberstes Fenster unter (x, y).
    pub fn fenster_bei(&self, x: i32, y: i32) -> Option<usize> {
        self.stapel.iter().rev().copied().find(|&s| {
            self.slots[s].as_ref().and_then(|f| f.fenster.as_ref()).is_some_and(|f| f.enthaelt(x, y))
        })
    }

    /// Hintergrundbild (Funktion 15) auf Bildschirmgrösse bringen (15.3/15.9).
    pub fn hintergrund_rendern(&mut self) {
        let (bw, bh) = self.hg_groesse;
        if bw == 0 || bh == 0 || self.hg_daten.len() < (bw * bh * 3) as usize {
            self.hintergrund_bild = None;
        } else {
            let (w, h) = (self.w as usize, self.h as usize);
            let mut p = Puffer::neu(w, h, 0);
            for y in 0..h {
                for x in 0..w {
                    let (sx, sy) = if self.hg_modus == 1 {
                        (x as u32 % bw, y as u32 % bh)
                    } else {
                        ((x as u64 * u64::from(bw) / w as u64) as u32, (y as u64 * u64::from(bh) / h as u64) as u32)
                    };
                    let o = ((sy * bw + sx) * 3) as usize;
                    let c = u32::from(self.hg_daten[o + 2]) << 16 | u32::from(self.hg_daten[o + 1]) << 8 | u32::from(self.hg_daten[o]);
                    p.px[y * w + x] = zu565(c);
                }
            }
            self.hintergrund_bild = Some(p);
        }
        self.hg_zuletzt = Clip { x0: 0, y0: 0, x1: self.w, y1: self.h };
        self.alles();
        for fz in self.slots.iter_mut().flatten() {
            fz.hg_ev = true;
        }
        wecken();
    }

    /// Fensterliste für die Taskleiste (ESP32-OS-Erweiterung).
    pub fn fenster_liste(&self) -> Vec<FensterInfo> {
        let aktiv = self.aktiv();
        self.stapel
            .iter()
            .filter_map(|&s| {
                let fz = self.slots[s].as_ref()?;
                let f = fz.fenster.as_ref()?;
                Some(FensterInfo {
                    slot: s,
                    pid: fz.pid,
                    tid: fz.tid,
                    titel: if f.titel.is_empty() { fz.name.clone() } else { f.titel.clone() },
                    aktiv: aktiv == Some(s),
                    minimiert: f.minimiert,
                    ebene: f.ebene,
                })
            })
            .collect()
    }

    /// Zeigerbild an der aktuellen Mausposition (Fenster darunter bestimmt).
    fn zeigerbild(&self) -> &crate::zeiger::Zeigerbild {
        let h = self
            .fenster_bei(self.maus.x, self.maus.y)
            .and_then(|s| self.slots[s].as_ref()?.fenster.as_ref())
            .map_or(0, |f| f.zeiger);
        match h.checked_sub(1).and_then(|i| self.zeiger.get(i as usize)).and_then(|z| z.as_ref()) {
            Some((_, b)) => b,
            None => &self.pfeil,
        }
    }

    /// Bildschirmrechteck des Zeigers (für Dirty-Rects).
    pub fn zeiger_rechteck(&self) -> Clip {
        let z = self.zeigerbild();
        let (x, y) = (self.maus.x - z.hot.0, self.maus.y - z.hot.1);
        Clip { x0: x, y0: y, x1: x + 32, y1: y + 32 }
    }

    /// [`Welt::komponieren_teil`], während eines Übergangs in Streifen (Z123):
    /// Dann wird jeder Punkt mehrmals gelesen und geschrieben (Fenster, altes
    /// Bild darüber). Am Stück holte jeder Durchgang alles neu aus dem PSRAM;
    /// ein Streifen passt samt seinen Quellen in den L2-Cache.
    pub fn komponieren_streifen(&self, ziel: &mut Puffer, r: Clip) {
        const STREIFEN: i32 = 24;
        let hoch = if self.abgaenge.is_empty() && self.einblenden.is_none() { r.y1 - r.y0 } else { STREIFEN };
        let mut y = r.y0;
        while y < r.y1 {
            let bis = (y + hoch).min(r.y1);
            self.komponieren_teil(ziel, Clip { y0: y, y1: bis, ..r });
            y = bis;
        }
    }

    /// Nur das Rechteck `r` zusammensetzen (Dirty-Rect).
    pub fn komponieren_teil(&self, ziel: &mut Puffer, r: Clip) {
        let mut z = Zeichner::neu(ziel);
        z.clip = z.clip.schnitt(r);
        if z.clip.leer() {
            return;
        }
        let (x0, y0) = (z.clip.x0, z.clip.y0);
        let (cw, ch) = (z.clip.x1 - x0, z.clip.y1 - y0);
        // Fenster sind undurchsichtige Rechtecke: ab dem obersten, das das
        // Rechteck ganz bedeckt, ist alles darunter unsichtbar (B5: beim
        // Scrollen im Browser setzt der Compositor sonst Hintergrund, Bild
        // und alle Fenster neu – und hält dabei die Sperre)
        // (Z81: bei runden Ecken gilt das nur neben den Ecken)
        let bedeckt = self.stapel.iter().rposition(|&s| {
            self.slots[s].as_ref().and_then(|f| f.fenster.as_ref()).is_some_and(|f| {
                let (b, h, u) = (f.w, f.h, f.umriss(self.w));
                let r = u.luft + u.ecken.max();
                let in_x = |r: i32| f.x + r <= x0 && f.x + b - r >= x0 + cw;
                let in_y = |r: i32| f.y + r <= y0 && f.y + h - r >= y0 + ch;
                !f.minimiert && self.einblenden.is_none_or(|e| e.slot != s) && in_x(u.luft) && in_y(u.luft) && (in_x(r) || in_y(r))
            })
        });
        if bedeckt.is_none() {
            z.fuellen565(x0, y0, cw, ch, zu565(self.hintergrund));
            if let Some(b) = &self.hintergrund_bild {
                z.puffer(b, 0, 0);
            }
        }
        self.stapel_zeichnen(&mut z, bedeckt.unwrap_or(0), &|_| false, self.leuchten, self.einblenden, true);
        if let Some((y, weg)) = self.zurueckgeste {
            zurueckblase_zeichnen(&mut z, y, weg);
        }
        // Zeiger obenauf (nur im Touchpad-Modus sichtbar)
        if self.touchpad {
            let zb = self.zeigerbild();
            let (x0, y0) = (self.maus.x - zb.hot.0, self.maus.y - zb.hot.1);
            for yy in 0..32 {
                for xx in 0..32 {
                    let p = zb.px[(yy * 32 + xx) as usize];
                    if p >> 24 >= 128 {
                        z.pixel(x0 + xx, y0 + yy, p & 0xFF_FFFF);
                    }
                }
            }
        }
    }

    /// Fenster ab Stelle `ab` des Stapels von unten nach oben zeichnen, ohne
    /// das in Slot `ohne`; `leuchten` = Knopf unter dem Finger, `blende` =
    /// Fenster, das gerade erscheint, `abgaenge`: samt den alten Bildern.
    fn stapel_zeichnen(&self, z: &mut Zeichner<'_>, ab: usize, ohne: &dyn Fn(usize) -> bool, leuchten: Option<Leuchten>, blende: Option<Einblenden>, abgaenge: bool) {
        // geschlossene Programmfenster: unter dem ersten Dienst der oberen
        // Ebenen (Taskleiste, Tastatur)
        let mut offen = abgaenge && !self.abgaenge.is_empty() && self.stapel.get(ab).is_none_or(|&s| self.ebene_von(s) <= 0);
        for &s in self.stapel[ab..].iter().filter(|&&s| !ohne(s)) {
            if offen && self.ebene_von(s) > 0 {
                offen = false;
                self.abgaenge_zeichnen(z, None, false);
            }
            if let Some(f) = self.slots[s].as_ref().and_then(|f| f.fenster.as_ref())
                && !f.minimiert
            {
                match blende.filter(|e| e.slot == s) {
                    Some(e) if e.anteil == 0 => continue,
                    Some(e) => self.fenster_blenden(z, s, f, e.anteil),
                    None => self.fenster_einsetzen(z, s, f, f.y),
                }
                if let Some(l) = leuchten.filter(|l| l.slot == s) {
                    leuchten_zeichnen(z, f, l.lage);
                }
                if abgaenge && !self.abgaenge.is_empty() {
                    self.abgaenge_zeichnen(z, Some(s), false);
                }
            }
        }
        if offen {
            self.abgaenge_zeichnen(z, None, false);
        }
        if abgaenge {
            self.abgaenge_zeichnen(z, None, true);
        }
    }

    /// Fenster `f` (Slot `s`) mit Schatten und Ecken auf Höhe `y`.
    fn fenster_einsetzen(&self, z: &mut Zeichner<'_>, s: usize, f: &Fenster, y: i32) {
        let u = f.umriss(self.w);
        let bild = f.bild();
        if u == Umriss::default() {
            z.puffer(&bild, f.x, y);
        } else {
            let (b, h) = (bild.w as i32, bild.h as i32);
            let staerke = crate::thema::farben().schatten;
            let staerke = if self.aktiv() == Some(s) { staerke } else { staerke / 2 };
            z.schatten(f.x + u.luft, y + u.luft, b - 2 * u.luft, h - 2 * u.luft, 16, SCHATTEN, SCHATTEN_VERSATZ, staerke);
            fenster_rund(z, &bild, f.x, y, u);
        }
    }

    /// Z81: dasselbe mit `anteil`/32 Deckung über dem, was schon da steht –
    /// in Streifen, damit wenig Untergrund gemerkt werden muss.
    fn fenster_blenden(&self, z: &mut Zeichner<'_>, s: usize, f: &Fenster, anteil: i32) {
        const STREIFEN: i32 = 24;
        // Menüs enthalten ringsum ein Stück Hintergrund: die bleiben stehen
        let weg = if matches!(f.stil, 3 | 4) { (32 - anteil) * EINBLENDEN_WEG / 24 } else { 0 };
        let clip = z.clip;
        let (x0, x1) = (clip.x0.max(0) as usize, clip.x1.max(0) as usize);
        let mut unten = vec![0u16; x1.saturating_sub(x0) * STREIFEN as usize];
        let mut y = clip.y0.max(0);
        while y < clip.y1 && x0 < x1 {
            let bis = (y + STREIFEN).min(clip.y1);
            let zeilen = || (y as usize..bis as usize).zip(0..);
            for (zy, i) in zeilen() {
                let a = zy * z.p.w;
                unten[i * (x1 - x0)..][..x1 - x0].copy_from_slice(&z.p.px[a + x0..a + x1]);
            }
            z.clip = Clip { y0: y, y1: bis, ..clip };
            self.fenster_einsetzen(z, s, f, f.y + weg);
            for (zy, i) in zeilen() {
                let a = zy * z.p.w;
                crate::grafik::mischen_zeile(&mut z.p.px[a + x0..a + x1], &unten[i * (x1 - x0)..], (32 - anteil) as u32);
            }
            y = bis;
        }
        z.clip = clip;
    }

    /// Z81: Was am Bildschirmpunkt (`x`, `y`) liegt, in `ziel` zeichnen – ohne
    /// das Fenster in Slot `ohne` und ohne das Aufleuchten unter dem Finger
    /// (Untergrund für Glas: das Bild bleibt stehen, solange das Glas offen ist).
    pub fn untergrund(&self, ziel: &mut Puffer, x: i32, y: i32, ohne: Option<usize>) {
        let mut z = Zeichner::neu(ziel);
        let (w, h) = (z.p.w as i32, z.p.h as i32);
        z.fuellen565(0, 0, w, h, zu565(self.hintergrund));
        (z.ox, z.oy) = (-x, -y);
        if let Some(b) = &self.hintergrund_bild {
            z.puffer(b, 0, 0);
        }
        // Eine Bildschirmtastatur, die eben verschwindet, bliebe sonst im Glas
        // einer Auswahl stehen, die im selben Moment aufgeht
        let tastatur = !self.tastatur_manuell.unwrap_or(self.textfokus.is_some());
        let weg = |s: usize| Some(s) == ohne || tastatur && self.slots[s].as_ref().is_some_and(|f| f.name == "@tastatur");
        self.stapel_zeichnen(&mut z, 0, &weg, None, None, false);
    }

    /// Z100: Fenster und Knopf fürs Zurückgehen: das oberste Menü oder das
    /// aktive Programm.
    fn zurueckziel(&self) -> Option<(usize, u32)> {
        let aktiv = self.aktiv();
        let kommt_in_frage = |s: usize| aktiv == Some(s) || self.ebene_von(s) > 0;
        self.stapel.iter().rev().copied().filter(|&s| kommt_in_frage(s)).find_map(|s| {
            let fz = self.slots[s].as_ref()?;
            fz.fenster.as_ref().filter(|f| !f.minimiert)?;
            // das aktive Programm entscheidet: was darunter liegt, nicht mehr
            (fz.zurueck != 0 || aktiv == Some(s)).then_some((s, fz.zurueck))
        }).filter(|z| z.1 != 0)
    }

    pub fn zurueck_da(&self) -> bool {
        !crate::thema::oldschool() && self.zurueckziel().is_some()
    }

    /// Blase am Rand zeigen (`y`, Weg) oder wegnehmen.
    pub fn zurueck_zeigen(&mut self, neu: Option<(i32, i32)>) {
        if neu == self.zurueckgeste {
            return;
        }
        for (y, _) in [core::mem::replace(&mut self.zurueckgeste, neu), neu].into_iter().flatten() {
            let r = BLASE / 2 + 9;
            self.markiere(Clip { x0: 0, y0: y - r, x1: blase_x(ZURUECK_WEG) + r, y1: y + r });
        }
        wecken();
    }

    /// Zurück, als hätte man den Knopf angetippt.
    pub fn zurueck(&mut self) {
        let Some((s, id)) = self.zurueckziel() else { return };
        if let Some(fz) = self.slots[s].as_mut()
            && fz.gedrueckte_knoepfe.len() < KNOPF_PUFFER
        {
            fz.gedrueckte_knoepfe.push_back(id << 8);
            // (wie ein Tipp: die neue Seite blendet über)
            fz.knopf_um = Some(crate::zeit::nanos());
        }
        wecken();
    }

    /// Z81: Finger liegt auf (Tippen oder Halten, kein Wischen) bzw. ist weg:
    /// den Knopf darunter hervorheben. Bei jedem Abtasten zu rufen, auch
    /// ohne Finger (Nachleuchten).
    pub fn leuchten_setzen(&mut self, p: Option<(i32, i32)>, jetzt: u64) {
        match p {
            // (nicht im Stil „KolibriOS“: dort war es nie so)
            Some((x, y)) => {
                let neu = self.fenster_bei(x, y).filter(|_| !crate::thema::oldschool() && self.neben_klappe(x, y).is_none()).and_then(|s| {
                    let f = self.slots[s].as_ref()?.fenster.as_ref()?;
                    let k = knopf_bei(f, x - f.x, y - f.y)?;
                    (!k.kein_rahmen && k.w * k.h <= LEUCHTEN_MAX).then_some(Leuchten { slot: s, lage: (k.x, k.y, k.w, k.h), bis: u64::MAX })
                });
                if neu.map(|l| (l.slot, l.lage)) != self.leuchten.map(|l| (l.slot, l.lage)) || neu.map(|l| l.bis) != self.leuchten.map(|l| l.bis) {
                    self.leuchten_markieren();
                    self.leuchten = neu;
                    self.leuchten_markieren();
                }
            }
            None => {
                if let Some(l) = self.leuchten.as_mut()
                    && l.bis == u64::MAX
                {
                    l.bis = jetzt + NACHLEUCHTEN_NS;
                }
                self.leuchten_takt(jetzt);
            }
        }
    }

    /// Der gedrückte Knopf gehört zu einem Bild, das gerade abtritt.
    pub(crate) fn leuchten_ende(&mut self, s: usize) {
        if self.leuchten.is_some_and(|l| l.slot == s) {
            self.leuchten_markieren();
            self.leuchten = None;
        }
    }

    /// Z81: Abgelaufenes Nachleuchten entfernen.
    pub fn leuchten_takt(&mut self, jetzt: u64) {
        if self.leuchten.is_some_and(|l| jetzt >= l.bis) {
            self.leuchten_markieren();
            self.leuchten = None;
        }
    }

    fn leuchten_markieren(&mut self) {
        if let Some(l) = self.leuchten
            && let Some(f) = self.slots.get(l.slot).and_then(|f| f.as_ref()).and_then(|f| f.fenster.as_ref())
        {
            let (x, y) = (f.x + l.lage.0, f.y + l.lage.1);
            self.markiere(Clip { x0: x, y0: y, x1: x + l.lage.2, y1: y + l.lage.3 });
        }
    }

    /// Bildschirm zusammensetzen (ein Weg für Vollbild und Dirty-Rects).
    pub fn komponieren(&self, ziel: &mut Puffer) {
        self.komponieren_teil(ziel, Clip { x0: 0, y0: 0, x1: self.w, y1: self.h });
    }

    // ---------------------------------------------------------- Eingabe

    /// Z125: Liegt (x, y) neben dem obersten offenen Menü (Startmenü,
    /// Kontextmenü, Ordner, Karte)? Dann gilt ein Druck nur ihm – es schliesst
    /// sich, und darunter geschieht nichts. Was darüber liegt (seine eigenen
    /// Dialoge), Taskleiste, Tastatur und andere Fenster der oberen Ebenen
    /// bleiben bedienbar; im Stil „KolibriOS“ geht der Tipp wie früher durch.
    fn neben_klappe(&self, x: i32, y: i32) -> Option<usize> {
        if crate::thema::oldschool() {
            return None;
        }
        let i = self.klappe_oben()?;
        match self.fenster_bei(x, y) {
            Some(s) if self.stapel[i..].contains(&s) => None,
            Some(s) if self.ebene_von(s) >= 1 && !self.slots[s].as_ref().is_some_and(|f| f.klappe) => None,
            _ => Some(self.stapel[i]),
        }
    }

    /// Zeiger an (x, y) mit Tastenzustand `tasten` (Bit 0 links, 1 rechts, 2 Mitte).
    pub fn maus(&mut self, x: i32, y: i32, tasten: u32) {
        let x = x.clamp(0, self.w - 1);
        let y = y.clamp(0, self.h - 1);
        let alt = self.maus.tasten;
        let gedrueckt = tasten & !alt;
        let los = alt & !tasten;
        let bewegt = x != self.maus.x || y != self.maus.y;
        if self.touchpad && bewegt {
            let alt = self.zeiger_rechteck();
            self.markiere(alt);
        }
        self.maus.x = x;
        self.maus.y = y;
        if self.touchpad && bewegt {
            let neu = self.zeiger_rechteck();
            self.markiere(neu);
        }
        self.maus.tasten = tasten;
        if gedrueckt != 0 {
            self.nur_klappe = self.neben_klappe(x, y);
        }
        if gedrueckt & 3 != 0 && self.nur_klappe.is_none() {
            if let Some(s) = self.fenster_bei(x, y) {
                if self.ebene_von(s) >= -1 {
                    self.aktivieren(s);
                }
                // Z116: Das Programm wartet auf eine Antwort – die Frage bleibt
                // oben, und ein Tipp daneben gilt ihm nicht
                let frage = self.frage_vor(s);
                if let Some(d) = frage {
                    self.aktivieren(d);
                }
                // alte Knöpfe nur während des Neuzeichnens (höchstens
                // NEUZEICHNEN_HALTEN_NS, Review Q2: nicht für immer)
                let jetzt = crate::zeit::nanos();
                let zeichnet = self.slots[s]
                    .as_ref()
                    .and_then(|f| f.neuzeichnen_seit)
                    .is_some_and(|t| jetzt.saturating_sub(t) < NEUZEICHNEN_HALTEN_NS);
                if let Some(f) = self.slots[s].as_ref().and_then(|f| f.fenster.as_ref())
                    && let Some(k) = knopf_bei(f, x - f.x, y - f.y).or_else(|| {
                        f.knoepfe_vorher.iter().rev().filter(|_| zeichnet).find(|k| k.enthaelt(x - f.x, y - f.y))
                    })
                    && (frage.is_none() || k.system)
                {
                    self.druck = Some((s, k.id, tasten, (k.x, k.y, k.w, k.h)));
                    self.tipp_um = MESSEN.load(core::sync::atomic::Ordering::Relaxed).then_some(jetzt);
                }
            }
        }
        if los != 0
            && let Some((s, id, t, (kx, ky, kw, kh))) = self.druck
            && los & t != 0
        {
            self.druck = None;
            let noch_drin = self.slots[s]
                .as_ref()
                .and_then(|f| f.fenster.as_ref())
                .is_some_and(|f| (kx..kx + kw).contains(&(x - f.x)) && (ky..ky + kh).contains(&(y - f.y)));
            if noch_drin {
                // Schliessen mit offener Frage: erst die Frage
                let s = if id == 1 { self.frage_vor(s).unwrap_or(s) } else { s };
                if id == 0xFFFF {
                    // mit der Frage davor, sonst bliebe sie allein stehen
                    for s in self.frage_vor(s).into_iter().chain([s]) {
                        self.markiere_fenster(s);
                        self.abgang_minimieren(s);
                        if let Some(f) = self.slots[s].as_mut().and_then(|f| f.fenster.as_mut()) {
                            f.minimiert = true;
                        }
                    }
                    // Z19: wie Funktion 18.22 – Taskleiste sofort, Kopf des
                    // neu aktiven Fensters aktiv zeichnen
                    self.liste_geaendert();
                    if let Some(a) = self.aktiv() {
                        self.kopf_neu(a);
                        self.markiere_fenster(a);
                    }
                } else if let Some(fz) = self.slots[s].as_mut()
                    && fz.gedrueckte_knoepfe.len() < KNOPF_PUFFER
                {
                    fz.knopf_melden(id << 8 | (t & !1 & 0xFF));
                    fz.knopf_um = Some(crate::zeit::nanos());
                }
            }
        }
        if gedrueckt != 0 || los != 0 {
            BERUEHRT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
        if bewegt || gedrueckt != 0 || los != 0 {
            let aktiv = self.aktiv();
            // Über einem System-Fenster der obersten Ebene (Tastatur, Taskleiste,
            // Kontextmenü) gehört die Maus nur diesem – wie in KolibriOS, wo das
            // angeklickte Fenster aktiv würde und die anderen nichts merken.
            let system = self.fenster_bei(x, y).filter(|&s| self.ebene_von(s) >= 1);
            // Die App-Übersicht, die Karte der Glas-Insel und die
            // Schnelleinstellungen schliessen bei einem Druck auf die
            // Taskleiste: nur den müssen sie erfahren. Ein Tipp auf das
            // Sperrbild oder eine Mitteilung darüber geht sie nichts an
            // (Review 22.12.: „Entsperren“ liegt über „Alle schliessen“).
            let leiste = system.and_then(|s| self.slots[s].as_ref()).is_some_and(|f| matches!(f.name.as_str(), "@taskbar" | "@insel"));
            let fragen: [u32; 2] = {
                let mut n = self.slots.iter().flatten().filter(|f| f.rueckfrage && f.fenster.is_some()).map(|f| f.pid);
                [n.next().unwrap_or(0), n.next().unwrap_or(0)]
            };
            let fragen = if crate::thema::oldschool() { [0; 2] } else { fragen };
            // (ein Menü über der Frage gehört zu ihr)
            let menue = self.klappe_oben().map(|i| self.stapel[i]).filter(|&s| self.frage_vor(s).is_none());
            // Druck neben einem Menü: bis zum Loslassen erfährt nur dieses davon
            let nur = self.nur_klappe.filter(|_| gedrueckt | los | tasten != 0);
            for (s, fz) in self.slots.iter_mut().enumerate() {
                let Some(fz) = fz else { continue };
                // wartet das Programm auf eine Antwort, erfährt nur die Frage davon
                if gedrueckt != 0 && fragen.contains(&fz.pid) && !fz.rueckfrage && menue != Some(s) {
                    continue;
                }
                if nur.is_some_and(|k| k != s) {
                    continue;
                }
                let erfaehrt = leiste && matches!(fz.name.as_str(), "@uebersicht" | "@inselkarte" | "@schnell");
                if system.is_some_and(|sy| sy != s) && !erfaehrt && nur != Some(s) {
                    continue;
                }
                let inaktiv_sperre = fz.maske & 0x8000_0000 != 0 && aktiv != Some(s);
                let aussen = fz.maske & 0x4000_0000 != 0
                    && !fz.fenster.as_ref().is_some_and(|f| f.enthaelt(x, y));
                if !inaktiv_sperre && !aussen {
                    fz.maus_ev = true;
                    fz.maus_ereignisse |= (gedrueckt & 7) << 8 | (los & 7) << 16;
                    if gedrueckt != 0 {
                        fz.druck_lage = Some((x, y));
                    }
                }
            }
        }
        wecken();
    }

    /// Slot des Fensters, dessen Kopf (Titelleiste ohne Systemknöpfe) bei
    /// (x, y) liegt – nur Skin-Fenster der Ebene 0.
    /// Neben einem offenen Menü keiner: Der Finger schliesst nur das Menü.
    pub fn kopf_bei(&self, x: i32, y: i32) -> Option<usize> {
        if self.neben_klappe(x, y).is_some() {
            return None;
        }
        let s = self.fenster_bei(x, y)?;
        let f = self.slots[s].as_ref()?.fenster.as_ref()?;
        let (lx, ly) = (x - f.x, y - f.y);
        let im_kopf = matches!(f.stil, 3 | 4) && ly < self.skin.hoehe && f.ebene == 0;
        let auf_knopf = f.knoepfe.iter().any(|k| lx >= k.x && ly >= k.y && lx < k.x + k.w && ly < k.y + k.h);
        (im_kopf && !auf_knopf).then_some(s)
    }

    /// Liegt (x, y) in der Zeichenfläche des obersten Fensters an dieser
    /// Stelle (und nicht auf einem Knopf)?
    pub fn zeichenflaeche_bei(&self, x: i32, y: i32) -> bool {
        let Some(f) = self.fenster_bei(x, y).and_then(|s| self.slots[s].as_ref()).and_then(|f| f.fenster.as_ref()) else { return false };
        let (lx, ly) = (x - f.x, y - f.y);
        let auf_knopf = f.knoepfe.iter().any(|k| lx >= k.x && ly >= k.y && lx < k.x + k.w && ly < k.y + k.h);
        !f.minimiert && !auf_knopf && [f.zeichenflaeche, f.zeichenflaeche2].into_iter().flatten().any(|(zx, zy, zw, zh)| lx >= zx && ly >= zy && lx < zx + zw && ly < zy + zh)
    }

    /// Z129: Slot des Fensters bei (x, y), wenn es die Finger selbst nimmt.
    pub fn finger_fenster(&self, x: i32, y: i32) -> Option<usize> {
        self.fenster_bei(x, y).filter(|&s| self.slots[s].as_ref().is_some_and(|f| f.finger_selbst))
    }

    /// Z129: Finger an ein solches Fenster melden (Lage auf dem Schirm).
    pub fn finger(&mut self, s: usize, nr: usize, was: FingerArt, x: i32, y: i32) {
        let Some(fz) = self.slots.get_mut(s).and_then(Option::as_mut).filter(|f| f.finger_selbst) else { return };
        let (x, y) = fz.fenster.as_ref().map_or((x, y), |f| (x - f.x, y - f.y));
        // eine Bewegung ersetzt die vorige desselben Fingers
        if was == FingerArt::Bewegt
            && let Some(l) = fz.finger.back_mut().filter(|l| l.nr == nr && l.was == FingerArt::Bewegt)
        {
            (l.x, l.y) = (x, y);
        } else if fz.finger.len() < 64 || was == FingerArt::Zu {
            fz.finger.push_back(Finger { nr, was, x, y });
        }
        if was != FingerArt::Bewegt {
            BERUEHRT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
        wecken();
    }

    /// Fenster um (dx, dy) verschieben (Titelleiste ziehen). Unbewegliche
    /// und maximierte Fenster bleiben; die Titelleiste bleibt erreichbar.
    pub fn verschieben(&mut self, s: usize, dx: i32, dy: i32) {
        let (sw, sh) = (self.w, self.h);
        let hoehe = self.skin.hoehe;
        let alt = self.fenster_huelle(s);
        let Some(f) = self.slots[s].as_mut().and_then(|f| f.fenster.as_mut()) else { return };
        if f.unbeweglich || f.vor_max.is_some() {
            return;
        }
        f.x = f.x.saturating_add(dx).clamp(-f.w + 60, sw - 60);
        lage_neu();
        // Z19: `.max(0)` – ein Skin höher als der Bildschirm liess `clamp`
        // im Kern paniken
        f.y = f.y.saturating_add(dy).clamp(0, (sh - hoehe).max(0));
        self.markiere(alt);
        self.markiere_fenster(s);
    }

    /// Maximieren bzw. wiederherstellen (Doppeltipp auf die Titelleiste).
    /// Neue Grösse → Redraw-Ereignis an das Programm.
    pub fn maximieren_umschalten(&mut self, s: usize) {
        let (l, o, r, u) = self.arbeitsflaeche;
        let skin = self.skin.clone();
        let titel_farbe = self.titel_farbe();
        let alt = self.fenster_huelle(s);
        self.aktivieren(s);
        let Some(fz) = self.slots[s].as_mut() else { return };
        let Some(f) = fz.fenster.as_mut() else { return };
        if f.stil == 4 || f.unbeweglich {
            return; // feste Grösse
        }
        let vorher = f.vor_max;
        let (x, y, w, h) = match f.vor_max.take() {
            Some(v) => v,
            None => {
                f.vor_max = Some((f.x, f.y, f.w, f.h));
                (l, o, r - l + 1, u - o + 1)
            }
        };
        // neuer Puffer nur, wenn der System-Heap reicht – sonst bleibt das
        // Fenster, wie es ist (Fehlerbericht 24.11., grafik::Puffer::versuche)
        let Some(buf) = Puffer::versuche(w as usize, h as usize, f.arbeit & 0xFF_FFFF, crate::prozess::system_frei()) else {
            f.vor_max = vorher;
            return;
        };
        f.x = x;
        f.y = y;
        f.w = w;
        f.h = h;
        f.buf = bild_aus(buf);
        lage_neu();
        f.umriss_rahmen = f.umriss(self.w);
        fenster_zeichnen(f, &mut f.bild(), &skin, true, titel_farbe);
        fz.redraw = true;
        self.markiere(alt);
        self.markiere_fenster(s);
        wecken();
    }

    /// Zoom-Geste an das aktive Fenster (Faktor in Tausendstel, Mittelpunkt).
    pub fn zoom(&mut self, faktor_tausendstel: u32, mx: i32, my: i32) {
        if let Some(fz) = self.aktiv().and_then(|s| self.slots[s].as_mut()) {
            let z = u64::from(fz.zoom.0) * u64::from(faktor_tausendstel) / 1000;
            fz.zoom = (z.clamp(1, 1_000_000) as u32, mx, my);
            fz.maus_ev = true;
        }
        wecken();
    }

    /// Rollrad/Wischen: an das aktive Fenster (Funktion 37.7).
    pub fn scroll(&mut self, dx: i32, dy: i32) {
        if let Some(fz) = self.scroll_ziel().and_then(|s| self.slots[s].as_mut()) {
            fz.maus_ereignisse |= if dy != 0 { 1 << 15 } else { 0 } | if dx != 0 { 1 << 23 } else { 0 };
            fz.scroll.0 += dx;
            fz.scroll.1 += dy;
            fz.maus_ev = true;
        }
        wecken();
    }

    /// Wischen um (dx, dy) Bildpunkte; `neu` = der Finger beginnt eben. Wer
    /// nur Schritte kennt, bekommt sie je [`SCROLL_SCHRITT`] Punkte.
    pub fn scroll_px(&mut self, dx: i32, dy: i32, neu: bool) {
        let Some(fz) = self.scroll_ziel().and_then(|s| self.slots[s].as_mut()) else { return };
        if neu {
            fz.wisch_nr = fz.wisch_nr.wrapping_add(1);
            if !fz.px_rollen {
                fz.scroll_px = (0, 0);
            }
        }
        fz.scroll_px.0 += dx;
        fz.scroll_px.1 += dy;
        if fz.px_rollen {
            fz.maus_ereignisse |= if dy != 0 { 1 << 15 } else { 0 } | if dx != 0 { 1 << 23 } else { 0 };
            fz.maus_ev = true;
            wecken();
            return;
        }
        let (sx, sy) = (fz.scroll_px.0 / SCROLL_SCHRITT, fz.scroll_px.1 / SCROLL_SCHRITT);
        if sx != 0 || sy != 0 {
            fz.scroll_px.0 -= sx * SCROLL_SCHRITT;
            fz.scroll_px.1 -= sy * SCROLL_SCHRITT;
            self.scroll(sx, sy);
        }
    }

    /// Wem ein Wisch gilt (Slot).
    fn scroll_ziel(&self) -> Option<usize> {
        if let Some(k) = self.neben_klappe(self.maus.x, self.maus.y) {
            return Some(k);
        }
        // Z86: Wischen, das auf einer Leiste beginnt (Taskleiste, Glas-Insel;
        // Z110: oder auf dem Desktop), gehört ihr, wenn sie darauf hört –
        // sonst dem aktiven Fenster
        let leiste = self
            .fenster_bei(self.maus.x, self.maus.y)
            .filter(|&s| !crate::thema::oldschool() && self.ebene_von(s) != 0 && self.slots[s].as_ref().is_some_and(|f| f.maske & 32 != 0 && !f.finger_selbst));
        leiste.or_else(|| self.aktiv())
    }

    /// Taste an das aktive Fenster: `code` = Rückgabewert von Funktion 2
    /// (al=0, ah=ASCII, Bits 16–23 Scancode).
    pub fn taste(&mut self, code: u32) {
        if let Some(fz) = self.aktiv().and_then(|s| self.slots[s].as_mut())
            && fz.tasten.len() < 120
        {
            fz.tasten.push_back(code);
        }
        wecken();
    }

    /// Z75: Platz in der Tastenschlange des aktiven Fensters (ohne aktives
    /// Fenster gehen Tasten ohnehin verloren: voller Platz).
    pub fn tasten_frei(&mut self) -> usize {
        self.aktiv().and_then(|s| self.slots[s].as_ref()).map_or(120, |fz| 120usize.saturating_sub(fz.tasten.len()))
    }

    /// Z75: Zeichnet sich gerade ein sichtbares Fenster neu (höchstens
    /// [`NEUZEICHNEN_HALTEN_NS`])? Sein Bild ist dann erst halb fertig.
    pub fn zeichnet_gerade(&self, jetzt_ns: u64) -> bool {
        self.slots.iter().flatten().any(|f| f.neuzeichnen_seit.is_some_and(|t| jetzt_ns.saturating_sub(t) < NEUZEICHNEN_HALTEN_NS) && f.fenster.as_ref().is_some_and(|w| !w.minimiert))
    }
}

/// Q2.2: So lange hält der Bildschirm ein Fenster zurück, dessen Programm
/// neu zeichnet (danach zeigt er es trotzdem).
pub const NEUZEICHNEN_HALTEN_NS: u64 = 100_000_000;

/// Wischweg je Rollschritt (logische Punkte).
pub const SCROLL_SCHRITT: i32 = 12;

/// Höchstens so viele gedrückte Knöpfe warten je Faden (wie die
/// Tastenwarteschlange begrenzt, falls ein Programm nie abholt).
const KNOPF_PUFFER: usize = 32;

fn knopf_bei(f: &Fenster, x: i32, y: i32) -> Option<&Knopf> {
    f.knoepfe.iter().rev().find(|k| k.enthaelt(x, y))
}

impl Knopf {
    fn enthaelt(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// Z81: Fensterpuffer mit seinem Umriss einsetzen: Die Ecken mischen sich mit
/// dem, was darunter schon steht.
fn fenster_rund(z: &mut Zeichner<'_>, buf: &Puffer, x: i32, y: i32, u: Umriss) {
    let (l, e) = (u.luft, u.ecken);
    let (x0, y0, w, h) = (x + l, y + l, buf.w as i32 - 2 * l, buf.h as i32 - 2 * l);
    // je Ecke: Lage, Radius, Kante rechts?, Kante unten?
    let ecken = [
        (x0, y0, e.ol, false, false),
        (x0 + w - e.or, y0, e.or, true, false),
        (x0 + w - e.ur, y0 + h - e.ur, e.ur, true, true),
        (x0, y0 + h - e.ul, e.ul, false, true),
    ];
    // Untergrund der vier Ecken merken
    let mut unten = [[0u16; ECKE_MAX * ECKE_MAX]; 4];
    for (u, &(ex, ey, r, ..)) in unten.iter_mut().zip(&ecken) {
        for j in 0..r {
            for i in 0..r {
                u[j as usize * ECKE_MAX + i as usize] = zu565(z.lesen(ex + i, ey + j));
            }
        }
    }
    let clip = z.clip;
    z.clip = clip.schnitt(Clip { x0: x0 + z.ox, y0: y0 + z.oy, x1: x0 + z.ox + w, y1: y0 + z.oy + h });
    z.puffer(buf, x, y);
    z.clip = clip;
    for (u, &(ex, ey, r, rechts, tief)) in unten.iter().zip(&ecken) {
        for j in 0..r {
            for i in 0..r {
                let d = crate::grafik::eckendeckung(if rechts { r - 1 - i } else { i }, if tief { r - 1 - j } else { j }, r);
                if d < 32 {
                    z.mischen_px(ex + i, ey + j, u[j as usize * ECKE_MAX + i as usize], d);
                }
            }
        }
    }
}

/// Ab diesem Weg geht das Wischen vom Rand beim Loslassen zurück.
pub const ZURUECK_WEG: i32 = 56;
const BLASE: i32 = 40;

/// Mitte der Blase waagrecht: kommt mit dem Finger herein und bleibt dann
/// stehen.
fn blase_x(weg: i32) -> i32 {
    (weg * 3 / 4).min(ZURUECK_WEG * 3 / 4) - BLASE / 2 + 4
}

/// Runde Blase mit einem Winkel; in der Akzentfarbe, sobald Loslassen gilt.
fn zurueckblase_zeichnen(z: &mut Zeichner<'_>, y: i32, weg: i32) {
    let gilt = weg >= ZURUECK_WEG;
    let f = crate::thema::farben();
    let (x, d) = (blase_x(weg), if gilt { BLASE } else { BLASE - 6 });
    z.schatten(x - d / 2, y - d / 2, d, d, d / 2, 6, 2, if f.dunkel { 10 } else { 5 });
    z.scheibe(x, y, d, if gilt { crate::thema::akzent() } else if f.dunkel { 0x2A3650 } else { 0xFFFFFF });
    let c = if gilt { 0xFFFFFF } else { f.text };
    let (x, y) = (x * 10, y * 10);
    z.strich((x + 28, y - 60), (x - 32, y), 22, c);
    z.strich((x - 32, y), (x + 28, y + 60), 22, c);
}

/// Z81: gedrückten Knopf hervorheben: auf hellem Grund etwas dunkler, auf
/// dunklem heller. Nur, wenn es den Knopf noch gibt.
fn leuchten_zeichnen(z: &mut Zeichner<'_>, f: &Fenster, (x, y, w, h): (i32, i32, i32, i32)) {
    if !f.knoepfe.iter().any(|k| (k.x, k.y, k.w, k.h) == (x, y, w, h)) {
        return;
    }
    let grund = {
        let p = f.bild();
        let (mx, my) = ((x + 6).clamp(0, p.w as i32 - 1), (y + h / 2).clamp(0, p.h as i32 - 1));
        crate::grafik::von565(p.px[my as usize * p.w + mx as usize])
    };
    let hell = crate::dunkel::helligkeit(grund) > 120;
    let c = zu565(if hell { 0x000000 } else { 0xFFFFFF });
    // etwa quadratische kleine Knöpfe sind rund (Schliessen, Zurück, Musik)
    let rund = (w - h).abs() <= 4 && h <= 52 && !crate::thema::oldschool();
    let e = if rund { Ecken::rund(w.min(h) / 2) } else { knopf_ecken(h) };
    z.rund_mit(f.x + x, f.y + y, w, h, e, if hell { 5 } else { 7 }, &|_| c);
}

/// Z81: Farbwelt eines Fensters: Dienste (Taskleiste, Menü, Sperre) und
/// Programme mit eigenen Farben zeichnen unverändert.
pub fn farbwelt(ebene: i32, eigen: bool) -> Farbwelt {
    if crate::thema::oldschool() {
        if !eigen && ebene == 0 && crate::dunkel::AN.load(std::sync::atomic::Ordering::Relaxed) { Farbwelt::AltDunkel } else { Farbwelt::Echt }
    } else if eigen || ebene != 0 {
        Farbwelt::Echt
    } else if crate::dunkel::AN.load(std::sync::atomic::Ordering::Relaxed) {
        Farbwelt::Dunkel
    } else {
        Farbwelt::Hell
    }
}

/// Ecken eines Knopfs der Höhe `h`.
pub fn knopf_ecken(h: i32) -> Ecken {
    if crate::thema::oldschool() {
        return Ecken::default();
    }
    Ecken::rund(if h >= 24 { (h * 3 / 10).min(12) } else { (h / 5).min(4) })
}

/// Z81: Grund eines älteren Programms: das Glas seines Fensters, weisse
/// Flächen heller hinterlegt. Ohne Desktop oder „deckend“ eine feste Farbe.
pub fn grund_malen(z: &mut Zeichner<'_>, (x, y, w, h): (i32, i32, i32, i32), art: crate::thema::Grundart) {
    let f = crate::thema::farben();
    let hell = art == crate::thema::Grundart::Flaeche;
    match (crate::glas::desktop(), crate::thema::klarheit(&f.fenster)) {
        (Some(k), Some(m)) => {
            let lage = (z.schirm.0 + z.ox, z.schirm.1 + z.oy);
            crate::glas::innen(z, (x, y, w, h), &m, if hell { (0xFFFFFF, if f.dunkel { 12 } else { 110 }) } else { (0, 0) }, &k, lage);
        }
        _ if hell => z.fuellen565(x, y, w, h, zu565(f.flaeche)),
        _ => z.fuellen565(x, y, w, h, zu565(z.grund.filter(|_| crate::thema::oldschool()).unwrap_or(f.grund))),
    }
}

fn heller(c: u32, d: i32) -> u32 {
    let k = |v: u32| (v as i32 + d).clamp(0, 255) as u32;
    k(c >> 16 & 0xFF) << 16 | k(c >> 8 & 0xFF) << 8 | k(c & 0xFF)
}

/// Knopf im Stil „KolibriOS“: Verlauf mit heller und dunkler Kante.
fn knopf_alt(z: &mut Zeichner<'_>, x: i32, y: i32, w: i32, h: i32, farbe: u32) {
    for k in 0..h {
        let c = heller(farbe, 24 - (k * 40 / h.max(1)));
        z.fuellen565(x, y + k, w, 1, zu565(c));
    }
    let hell = heller(farbe, 60);
    let dunkel = heller(farbe, -70);
    z.fuellen565(x, y, w, 1, zu565(hell));
    z.fuellen565(x, y, 1, h, zu565(hell));
    z.fuellen565(x, y + h - 1, w, 1, zu565(dunkel));
    z.fuellen565(x + w - 1, y, 1, h, zu565(dunkel));
}

/// Knopf eines Programms zeichnen; `farbe` wie vom Programm angegeben. Graue
/// Knöpfe sind ein Schleier über dem Glas, weisse eine helle Taste, breite
/// weisse Zeilen (Listen) nur eine Haarlinie; Farben bleiben Farben.
pub fn knopf_zeichnen(z: &mut Zeichner<'_>, x: i32, y: i32, w: i32, h: i32, farbe: u32) {
    use crate::thema::{Grundart, grund_art, umrechnen};
    let farbe = farbe & 0xFF_FFFF;
    if crate::thema::oldschool() {
        let c = umrechnen(farbe, z.welt);
        return knopf_alt(z, x, y, w, h, c);
    }
    let f = crate::thema::farben();
    let e = knopf_ecken(h);
    if z.welt == Farbwelt::Echt {
        z.rund(x, y, w, h, e, farbe);
        return;
    }
    let schleier = |z: &mut Zeichner<'_>, (c, a): (u32, i32)| {
        let c = zu565(c);
        z.rund_mit(x, y, w, h, e, (a / 8).max(1) as u32, &|_| c);
    };
    let grau = |c: u32| {
        let k = [c >> 16 & 255, c >> 8 & 255, c & 255];
        k.iter().max().unwrap_or(&0) - k.iter().min().unwrap_or(&0) <= 24
    };
    match grund_art(farbe, z.welt) {
        Grundart::Grund | Grundart::Flaeche => {
            grund_malen(z, (x, y, w, h), Grundart::Grund);
            if w > 240 && h <= 64 {
                let (c, a) = f.linie;
                z.schleier(x, y + h - 1, w, 1, c, (a / 8) as u32);
            } else {
                schleier(z, f.perle);
            }
        }
        Grundart::Farbe if grau(farbe) && crate::dunkel::helligkeit(farbe) > 150 => {
            grund_malen(z, (x, y, w, h), Grundart::Grund);
            schleier(z, (f.fuellung.0, f.fuellung.1 * 5 / 4));
        }
        Grundart::Farbe => {
            grund_malen(z, (x, y, w, h), Grundart::Grund);
            z.rund(x, y, w, h, e, umrechnen(farbe, z.welt));
        }
    }
}

/// Bitmap an (x, 0) in den Zeichner kopieren.
fn bitmap(z: &mut Zeichner<'_>, b: &crate::skin::Bild, x: i32) {
    for yy in 0..b.h {
        for xx in 0..b.w {
            z.pixel(x + xx, yy, b.px[(yy * b.w + xx) as usize]);
        }
    }
}

/// Titelleiste, dann Rand links, rechts, unten – so breit, dass die
/// Lichtkante des Glases ganz darin liegt.
fn rahmen_teile(w: i32, h: i32, hoehe: i32) -> [(i32, i32, i32, i32); 4] {
    [(0, 0, w, hoehe), (0, hoehe, RAHMEN, h - hoehe), (w - RAHMEN, hoehe, RAHMEN, h - hoehe), (0, h - RAHMEN, w, RAHMEN)]
}

fn rahmen_material(m: &crate::glas::Material, aktiv: bool) -> crate::glas::Material {
    if aktiv { *m } else { crate::glas::Material { deckung: m.deckung - m.deckung / 8, ..*m } }
}

/// Z95: Glasfläche `l` (Lage im Arbeitsbereich eines solchen Fensters) mit
/// Eckradius `r` aus dem Material `m` vorrechnen, etwa eine Seitenleiste.
pub fn flaeche_vorrechnen(l: (i32, i32, i32, i32), r: i32, m: &crate::glas::Material) {
    let Some((k, m)) = crate::glas::desktop().zip(crate::thema::klarheit(m)) else { return };
    let (x, y) = crate::prozess::kern_abschnitt(|| mit_welt(|w| (w.arbeitsflaeche.0 + RAHMEN, w.arbeitsflaeche.1 + w.skin.hoehe)));
    crate::glas::stueck_bereiten((x + l.0, y + l.1, l.2, l.3), Ecken::rund(r), &m, &k, (0, 0, l.2, l.3));
}

/// Z95: Rahmen eines Fensters, das die Arbeitsfläche füllt (die meisten
/// Programme), in Ruhe vorrechnen – am Board 60 ms, die sonst das Öffnen
/// aufhalten. `i`-ter Teil (erst aktiv, dann inaktiv); false: alle da.
pub fn rahmen_vorrechnen(i: usize) -> bool {
    let farben = crate::thema::farben();
    let Some((k, m)) = crate::glas::desktop().zip(crate::thema::klarheit(&farben.fenster)) else { return false };
    let (x, y, w, h, hoehe) = crate::prozess::kern_abschnitt(|| {
        mit_welt(|w| {
            let (l, o, r, u) = w.arbeitsflaeche;
            (l, o, r - l + 1, u - o + 1, w.skin.hoehe)
        })
    });
    let Some(&(tx, ty, tw, th)) = rahmen_teile(w, h, hoehe).get(i % 4).filter(|_| i < 8) else { return false };
    let l = LUFT;
    crate::glas::stueck_bereiten((x + l, y + l, w - 2 * l, h - 2 * l), Ecken::rund(ECKE_BREIT), &rahmen_material(&m, i < 4), &k, (tx - l, ty - l, tw, th));
    true
}

/// Z81: Glas des Rahmens: Titelleiste und Ränder als Teile einer einzigen
/// Fläche in der Grösse des Fensters (`kopf`: nur die Titelleiste).
fn rahmen_glas(f: &Fenster, p: &mut Puffer, skin: &Skin, aktiv: bool, nur_kopf: bool) {
    let farben = crate::thema::farben();
    let (w, h, hoehe, u) = (f.w, f.h, skin.hoehe.min(f.h), f.umriss_rahmen);
    let l = u.luft;
    let flaeche = (l, l, w - 2 * l, h - 2 * l);
    let glas = crate::glas::desktop().zip(crate::thema::klarheit(&farben.fenster));
    let schirm = (f.x, f.y);
    let mut z = Zeichner::neu(p);
    let ganz = z.clip;
    let teile = rahmen_teile(w, h, hoehe);
    // Kopf und Rahmen werden stets nacheinander gerufen (`rahmen_zeichnen`,
    // `kopf_zeichnen`): jeder nur sein Teil
    for &(x, y, b, t) in if nur_kopf { &teile[..1] } else { &teile[1..] } {
        z.clip = ganz.schnitt(Clip { x0: x, y0: y, x1: x + b, y1: y + t });
        match &glas {
            Some((k, m)) => {
                let m = rahmen_material(m, aktiv);
                // (Z95: jeder Teil für sich gemerkt)
                crate::glas::flaeche_teil(&mut z, flaeche, u.ecken, &m, k, schirm, (x - l, y - l, b, t));
            }
            None => z.fuellen565(x, y, b, t, zu565(farben.grund)),
        }
    }
}

/// Unter der Titelleiste bleibt vom gewölbten Rand nur der schmale Rahmen:
/// Links und rechts läuft die Wölbung deshalb nach unten aus, statt an der
/// Unterkante der Leiste mit einer Stufe zu enden.
fn kopf_auslauf(f: &Fenster, p: &mut Puffer, hoehe: i32, aktiv: bool) {
    const LANG: i32 = 16;
    let Some((k, m)) = crate::glas::desktop().zip(crate::thema::klarheit(&crate::thema::farben().fenster)) else { return };
    let m = rahmen_material(&m, aktiv);
    let (breit, y) = (m.rand + 2, hoehe - LANG);
    if y < ECKE_BREIT || f.w < 4 * breit {
        return;
    }
    let mut glatt = Puffer::neu(breit as usize, LANG as usize, 0);
    for x in [RAHMEN, f.w - RAHMEN - breit] {
        crate::glas::innen(&mut Zeichner::neu(&mut glatt), (0, 0, breit, LANG), &m, (0, 0), &k, (f.x + x, f.y + y));
        for (j, reihe) in glatt.px.chunks_exact(breit as usize).enumerate() {
            let ziel = (y as usize + j) * p.w + x as usize;
            let Some(ziel) = p.px.get_mut(ziel..ziel + breit as usize) else { return };
            for (a, b) in ziel.iter_mut().zip(reihe) {
                *a = crate::grafik::mischen565(*a, *b, (j as u32 + 1) * 32 / LANG as u32);
            }
        }
    }
}

/// Z81: Titelleiste: Titel links, rechts zwei schwebende runde Knöpfe.
fn kopf_modern(f: &Fenster, p: &mut Puffer, skin: &Skin, aktiv: bool) {
    let farben = crate::thema::farben();
    rahmen_glas(f, p, skin, aktiv, true);
    kopf_auslauf(f, p, skin.hoehe.min(f.h), aktiv);
    let (w, hoehe) = (f.w, skin.hoehe);
    let text = if aktiv { farben.text } else { farben.text2 };
    let mut z = Zeichner::neu(p);
    z.clip = Clip { x0: 0, y0: 0, x1: w, y1: hoehe.min(z.p.h as i32) };
    if f.flags & 1 != 0 && !f.titel.is_empty() {
        use crate::glatt::{Stil, breite, grundlinie, versal, zeichnen_gekuerzt};
        let platz = (w + if f.zugehoerig { skin.knopf_zu.0 } else { skin.knopf_min.0 } - 24).max(16);
        // schmale Fenster: kleinere Schrift statt eines kurzen Rests
        let stil = if breite(Stil::Titel, &f.titel) <= platz { Stil::Titel } else { Stil::TextFett };
        let y = hoehe / 2 - grundlinie(stil) + versal(stil) / 2;
        // über dem Anfang des Inhalts
        zeichnen_gekuerzt(&mut z, stil, 20 + (f.innenrand.0 - RAHMEN).max(0), y, &f.titel, text, platz);
    }
    for ((kx, ky, kw, kh), zu) in [(skin.knopf_min, false), (skin.knopf_zu, true)] {
        if !zu && f.zugehoerig {
            continue;
        }
        let (mx, my) = (w + kx + kw / 2, ky + kh / 2);
        if aktiv {
            let (c, a) = farben.perle;
            let c = zu565(c);
            z.rund_mit(mx - 16, my - 16, 32, 32, Ecken::rund(16), (a / 8) as u32, &|_| c);
        }
        let (mx, my) = (mx * 10, my * 10);
        if zu {
            z.strich((mx - 42, my - 42), (mx + 42, my + 42), 17, text);
            z.strich((mx + 42, my - 42), (mx - 42, my + 42), 17, text);
        } else {
            z.strich((mx - 50, my), (mx + 50, my), 17, text);
        }
    }
}

/// Kopf eines Skin-Fensters (Stil 3/4) inkl. Titel – wie
/// `drawwindow_IV_caption` (links-Bitmap, Basis gekachelt, oper rechts) und
/// `window._.draw_window_caption` (Titel 8×16 in Farbe `grab_text`).
pub fn kopf_zeichnen(f: &Fenster, p: &mut Puffer, skin: &Skin, aktiv: bool, titel_farbe: u32) {
    if skin.modern {
        kopf_modern(f, p, skin, aktiv);
        return;
    }
    let (w, hoehe) = (f.w, skin.hoehe);
    let titel = &f.titel;
    let mit_titel = f.flags & 1 != 0;
    let mut z = Zeichner::neu(p);
    z.clip = Clip { x0: 0, y0: 0, x1: w, y1: hoehe.min(z.p.h as i32) };
    match &skin.bilder {
        Some(b) => {
            let [links, oper, basis] = if aktiv { &b.aktiv } else { &b.inaktiv };
            bitmap(&mut z, links, 0);
            let ende = w - oper.w;
            let mut x = links.w;
            while basis.w > 0 && x < ende {
                bitmap(&mut z, basis, x);
                x += basis.w;
            }
            bitmap(&mut z, oper, ende);
        }
        None => {
            let c = if aktiv { skin.kopf_aktiv } else { skin.kopf_inaktiv };
            for k in 0..hoehe {
                z.fuellen565(0, k, w, 1, zu565(heller(c, 20 - k * 30 / hoehe.max(1))));
            }
            let aussen = if aktiv { skin.rahmen_aktiv.1 } else { skin.rahmen_inaktiv.1 };
            z.fuellen565(0, 0, w, 1, zu565(aussen));
            z.fuellen565(0, 0, 1, hoehe, zu565(aussen));
            z.fuellen565(w - 1, 0, 1, hoehe, zu565(aussen));
            for (b, zeichen) in [(skin.knopf_zu, b'x'), (skin.knopf_min, b'_')] {
                let bx = if b.0 < 0 { w + b.0 } else { b.0 };
                knopf_alt(&mut z, bx, b.1, b.2, b.3, if zeichen == b'x' { 0xB03030 } else { c });
                let gl = [u32::from(zeichen)];
                let cx = bx + (b.2 - 6) / 2;
                let cy = b.1 + (b.3 - 9) / 2 - if zeichen == b'x' { 1 } else { 2 };
                let farbe = zu565(0xFFFFFF);
                schrift::zeichnen(&gl, Kodierung::Cp866Klein, 1, cx, cy, &mut |x, y, w, h| z.fuellen565(x, y, w, h, farbe), None);
            }
        }
    }
    let (l, o, r, u) = skin.raender;
    if mit_titel && !titel.is_empty() && w - l - r > 0 {
        let zeichen = schrift::zeichen(titel.as_bytes(), Kodierung::Utf8, false, usize::MAX);
        let n = ((w - l - r) / 8) as usize;
        let farbe = zu565(titel_farbe);
        let ty = (hoehe - u - o) / 2 + o - 8;
        schrift::zeichnen(&zeichen[..zeichen.len().min(n)], Kodierung::Utf8, 1, l, ty, &mut |x, y, w, h| {
            z.fuellen565(x, y, w, h, farbe)
        }, None);
    }
}

/// Rahmen eines Skin-Fensters unterhalb des Kopfes: aussen 1, rahmen 3,
/// innen 1 Pixel (`drawwindow_IV`).
pub fn rahmen_zeichnen(f: &Fenster, p: &mut Puffer, skin: &Skin, aktiv: bool) {
    let (w, h, k) = (f.w, f.h, skin.hoehe);
    if skin.modern {
        rahmen_glas(f, p, skin, aktiv, false);
        return;
    }
    let (innen, aussen, rahmen) = if aktiv { skin.rahmen_aktiv } else { skin.rahmen_inaktiv };
    let mut z = Zeichner::neu(p);
    for (i, c) in [(0, aussen), (1, rahmen), (2, rahmen), (3, rahmen), (4, innen)] {
        let c = zu565(c);
        let oben = (k - 1).max(i);
        z.fuellen565(i, h - 1 - i, w - 2 * i, 1, c);
        z.fuellen565(i, oben, 1, h - i - oben, c);
        z.fuellen565(w - 1 - i, oben, 1, h - i - oben, c);
    }
}

/// Ganzes Fenster `f` nach Funktion 0 in sein Bild `p` zeichnen (Rahmen,
/// Kopf, Arbeitsbereich).
pub fn fenster_zeichnen(f: &Fenster, p: &mut Puffer, skin: &Skin, aktiv: bool, titel_farbe: u32) {
    let (w, h) = (f.w, f.h);
    let (ax, ay, aw, ah) = f.arbeitsbereich(skin);
    let fuellen = f.flags & 4 == 0;
    let arbeit = f.arbeit;
    match f.stil {
        3 | 4 => {
            rahmen_zeichnen(f, p, skin, aktiv);
            kopf_zeichnen(f, p, skin, aktiv, titel_farbe);
            if fuellen && h >= 26 {
                // (samt Innenrand: dort malt sonst niemand)
                let (ax, ay, aw, ah) = f.inneres(skin);
                let (grund, schirm) = (f.grund, (f.x, f.y));
                let mut z = Zeichner::neu(p);
                z.schirm = schirm;
                if grund == crate::thema::Grundart::Farbe {
                    z.rechteck(ax, ay, aw, ah, arbeit);
                } else {
                    grund_malen(&mut z, (ax, ay, aw, ah), grund);
                }
            }
        }
        0 | 2 => {
            let kopf = f.kopf & 0xFF_FFFF;
            let mut z = Zeichner::neu(p);
            if fuellen {
                z.rechteck(0, 0, w, h, arbeit);
            }
            if f.flags & 1 != 0 {
                z.fuellen565(0, 0, w, 21, zu565(kopf));
            }
            let c = zu565(heller(kopf, -60));
            z.fuellen565(0, 0, w, 1, c);
            z.fuellen565(0, h - 1, w, 1, c);
            z.fuellen565(0, 0, 1, h, c);
            z.fuellen565(w - 1, 0, 1, h, c);
            let _ = (ax, ay, aw, ah);
        }
        _ => {}
    }
}
