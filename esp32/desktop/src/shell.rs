//! ESP32-OS-Shell: Startbild (`@start`), Desktop-Symbole (`@icon`),
//! Taskleiste (`@taskbar`), Startmenü (`@menu`) und Info-Dialog (`info`) –
//! eigene Programme wie in KolibriOS, über die Systemfunktionen des Kerns.
//! Original-Symbole aus KolibriOS (`daten/icons32.png`), für Touch
//! vergrössert (Symbole 48 px, Zeilen ≥ 40 px bei logisch 640×360 ≙ ×2).

use kern::sys;
use kolibri::dekoder::Rgba;
use std::sync::Mutex;

/// NVS-Schlüssel des früheren Merkers „Spiele“ (Neustart in den alten
/// Launcher); den Launcher gibt es nicht mehr – die Firmware löscht ihn nur.
pub const MODUS_SCHLUESSEL: &str = "esp32os_modus";

/// Höhe der Taskleiste (logische Pixel; Knöpfe 41 px ≈ 7,1 mm).
pub const LEISTE_H: i32 = 48;
/// Name des Systems (Startbild, Info, Taskleiste).
pub const NAME: &str = "ESP32-OS";
pub const VERSION: &str = "1.3";

/// Eintrag im Startmenü und auf dem Desktop.
#[derive(Clone, Copy, Debug)]
pub struct Anwendung {
    /// Programmname (kern::ProgrammEintrag).
    pub programm: &'static str,
    /// Titel englisch / deutsch (Sprache: [`Anwendung::name`]).
    pub titel: &'static str,
    pub titel_de: &'static str,
    /// Index in icons32.png.
    pub symbol: usize,
    pub auf_desktop: bool,
}

impl Anwendung {
    /// Titel in der aktuellen Sprache.
    pub fn name(&self) -> &'static str {
        kern::sprache::t(self.titel, self.titel_de)
    }
}

/// Haken der Plattform (Board: Neustart, Spielekonsole). Am PC leer.
#[derive(Clone, Copy)]
pub struct Haken {
    pub neustart: fn(),
    /// Spiel starten (Neustart mit Startziel, `konsole::SpielId` als u8).
    pub spiel: fn(u8),
}

static HAKEN: Mutex<Option<Haken>> = Mutex::new(None);
static ANWENDUNGEN: Mutex<Vec<Anwendung>> = Mutex::new(Vec::new());

pub fn haken_setzen(h: Haken) {
    *HAKEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
}

/// Anwendungen für Menü und Desktop festlegen (Systemstart).
pub fn anwendungen_setzen(v: &[Anwendung]) {
    kern::kern_abschnitt(|| *ANWENDUNGEN.lock().unwrap_or_else(|e| e.into_inner()) = v.to_vec());
}

/// Programme fürs Startmenü und den Desktop (ohne im App-Store entfernte).
pub fn anwendungen() -> Vec<Anwendung> {
    // Sperre nur im Kern-Abschnitt (siehe SYMBOL_CACHE; Zwangsbeenden)
    // Kopie im Heap des Aufrufers (geschützt, nicht im Kern-Abschnitt): eine
    // Kopie im System-Heap bliebe liegen, wenn das Programm ohne Aufräumen
    // endet (M8, Dauertest 26.11.)
    sperre_vorbereiten(&ANWENDUNGEN);
    let mut v = kern::geschuetzt(|| ANWENDUNGEN.lock().unwrap_or_else(|e| e.into_inner()).clone());
    // D3: im App-Store entfernte Programme erscheinen nicht
    v.retain(|a| crate::appstore::sichtbar(a.programm));
    v
}

fn haken() -> Option<Haken> {
    kern::kern_abschnitt(|| *HAKEN.lock().unwrap_or_else(|e| e.into_inner()))
}

// ------------------------------------------------------------ Symbole

/// Symbole einzeln aus `daten/icons32.png`, beim Bauen zerlegt (build.rs,
/// O1): entpackt wird nur, was gezeigt wird.
mod erzeugt {
    include!(concat!(env!("OUT_DIR"), "/symbole.rs"));
}

/// Symbol `i` aus der Tabelle `t` (Kantenlänge `g`) entpacken.
fn symbol_entpacken(t: &[(usize, usize)], i: usize, g: u32) -> Rgba {
    let n = (g * g) as usize;
    let (a, l) = t[i];
    let px = kolibri::dekoder::inflate(&erzeugt::SYMBOLE_BLOB[a..a + l], 4 * n)
        .ok()
        .filter(|d| d.len() == 4 * n)
        .map(|d| d.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
        .unwrap_or_else(|| vec![0; n]);
    Rgba { w: g, h: g, px, delay: 0 }
}

/// Bereits skalierte Symbole (System-Heap; Skalieren kostet am Board viel
/// Zeit und verzögert das Neuzeichnen – währenddessen gehen Tipps verloren).
/// Nur im Kern-Abschnitt sperren: am Board legt `std::Mutex` sein
/// pthread-Objekt beim ersten Sperren im Heap des Aufrufers an – im
/// Programm-Heap wäre es nach dem Programmende weg (Absturz 22.11.).
static SYMBOL_CACHE: Mutex<Vec<(usize, u32, Rgba)>> = Mutex::new(Vec::new());

/// Symbol `i` in Grösse `g`.
/// Die Mutex der Standardbibliothek legt ihr Sperrobjekt beim ersten Sperren
/// an – im Heap dessen, der sperrt. Gemeinsame Mutexe deshalb zuerst im
/// Kern-Abschnitt sperren (Objekt im System-Heap); sonst läge es im Heap
/// eines Programms und zeigte nach dessen Ende ins Leere („failed to lock
/// mutex: Invalid argument“, Dauertest 26.11.).
pub(crate) fn sperre_vorbereiten<T>(m: &std::sync::Mutex<T>) {
    kern::kern_abschnitt(|| drop(m.lock()));
}

pub fn symbol(i: usize, g: u32) -> Rgba {
    let i = i.min(erzeugt::SYMBOLE_ANZAHL - 1);
    // M8 (Dauertest 26.11.): die Kopie für das Programm entsteht in seinem
    // eigenen Heap (geschützter Abschnitt). Vorher im Kern-Abschnitt, also im
    // System-Heap – endete das Programm ohne Aufräumen (Startmenü nach dem
    // Start eines Programms), blieb sie liegen: 12 Symbole × 9216 Bytes je
    // Menü, ~1 MB je Stunde im Dauertest.
    sperre_vorbereiten(&SYMBOL_CACHE);
    // Review 27.11.: nur kopieren, wenn der eigene Heap die Kopie fasst –
    // sonst endete das Programm mit „Speicher voll“, während es die
    // gemeinsame Sperre hält (am Board bliebe sie für immer belegt); dann
    // ohne Zwischenspeicher neu entpacken
    let bytes = (g as usize * g as usize).saturating_mul(4);
    let passt = kern::sys::programm_speicher_groesster_block().is_none_or(|b| b >= bytes + 4096);
    let gespeichert = if passt {
        kern::geschuetzt(|| SYMBOL_CACHE.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, gr, _)| *k == i && *gr == g).map(|(_, _, b)| b.clone()))
    } else {
        None
    };
    if let Some(b) = gespeichert {
        return b;
    }
    let b = symbol_entpacken(&erzeugt::SYMBOLE_32, i, 32);
    let b = if g == 32 { b } else { kolibri::libimg::skalieren(&b, g, g, true) };
    // in den gemeinsamen Zwischenspeicher eine eigene Kopie im System-Heap –
    // nur mit Reserve (eine Belegung im Kern-Abschnitt bricht bei leerem
    // System-Heap das ganze System ab; vorher geschah das mit der Meldung)
    if !kern::sys::system_belegung_moeglich(bytes) {
        return b;
    }
    kern::kern_abschnitt(|| {
        let mut c = SYMBOL_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if !c.iter().any(|(k, gr, _)| *k == i && *gr == g) {
            c.push((i, g, b.clone()));
        }
    });
    b
}

/// Symbol `i` in Grösse `g` nur im eigenen Heap, ohne den gemeinsamen
/// Zwischenspeicher (für Programme wie „Paare“, die viele verschiedene
/// Symbole zeigen – im System-Heap blieben sonst bis zu 20 Kopien liegen,
/// Lecktest 18.12.).
pub fn symbol_eigen(i: usize, g: u32) -> Rgba {
    let b = symbol_entpacken(&erzeugt::SYMBOLE_32, i.min(erzeugt::SYMBOLE_ANZAHL - 1), 32);
    if g == 32 { b } else { kolibri::libimg::skalieren(&b, g, g, true) }
}

/// Bild mit Alpha über einen bekannten Untergrund `hg(x, y)` mischen und
/// zeichnen (Funktion 65 kennt kein Alpha).
pub fn bild_auf(b: &Rgba, x: i32, y: i32, hg: impl Fn(i32, i32) -> u32) {
    // dunkles Design: der Grund ist umgerechnet – Symbole damit mischen
    // (sonst heller Saum um die Kanten)
    let dunkel = sys::dunkel_aktiv();
    let hg = |x: i32, y: i32| if dunkel { kern::dunkel::farbe(hg(x, y)) & 0xFF_FFFF } else { hg(x, y) };
    let mut m = b.clone();
    for yy in 0..b.h as i32 {
        for xx in 0..b.w as i32 {
            let p = b.px[(yy as u32 * b.w + xx as u32) as usize];
            let a = p >> 24;
            let u = hg(x + xx, y + yy);
            let k = |s: u32| ((p >> s & 255) * a + (u >> s & 255) * (255 - a)) / 255;
            m.px[(yy as u32 * b.w + xx as u32) as usize] = 0xFF00_0000 | k(16) << 16 | k(8) << 8 | k(0);
        }
    }
    kolibri::libimg::zeichnen(&m, x, y, m.w, m.h, 0, 0);
}

/// Knopf mit zentrierter Beschriftung (Schrift 8×16).
pub fn knopf_mit_text(id: u32, x: i32, y: i32, w: i32, h: i32, farbe: u32, beschriftung: &str, tf: u32) {
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, farbe);
    let n = beschriftung.chars().count() as i32 * 8;
    text(x + (w - n) / 2, y + (h - 16) / 2, beschriftung, tf);
}

fn text(x: i32, y: i32, t: &str, farbe: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | farbe & 0xFF_FFFF, t.as_bytes(), t.chars().count() as u32, 0);
}

fn text_gross(x: i32, y: i32, t: &str, farbe: u32, faktor: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | (faktor - 1) << 24 | farbe & 0xFF_FFFF, t.as_bytes(), t.chars().count() as u32, 0);
}

pub fn bildschirm() -> (i32, i32) {
    let g = sys::bildschirmgroesse();
    ((g >> 16) as i32 + 1, (g & 0xFFFF) as i32 + 1)
}

fn farbe(i: usize) -> u32 {
    let mut f = [0u8; 40];
    sys::stil(3, 0, 40, &mut f);
    u32::from_le_bytes([f[4 * i], f[4 * i + 1], f[4 * i + 2], f[4 * i + 3]])
}

/// Spieldaten von Doom/Quake (Shareware von id Software, nicht in ESP32-OS):
/// Doom übernimmt `DOOM1.WAD` beim ersten Start von der SD-Karte auf die
/// interne Partition, Quake liest `pak0.pak` von der SD-Karte.
pub const DOOM_WAD: [&str; 2] = ["/sys/doom/DOOM1.WAD", "/sd0/1/ESP32-OS/doom/DOOM1.WAD"];
pub const QUAKE_PAK: &str = "/sd0/1/ESP32-OS/quake/pak0.pak";

/// Hinweis (Titel, Text), wenn die Spieldaten von `id` fehlen.
pub fn spieldaten_fehlen(id: konsole::SpielId) -> Option<(&'static str, String)> {
    // Entwicklungs-Build (S5-Nachweis): Erststart nachstellen, ohne die
    // vorhandenen Spieldaten anzufassen – gesucht wird in einem leeren
    // Testordner
    let test = option_env!("ESP32OS_SPIELDATEN_TEST").is_some();
    let da = |p: &str| crate::dateimanager::art(&if test { p.replace("/ESP32-OS/", "/ESP32-OS/Spieldaten_Test/").replace("/sys/", "/sys/Spieldaten_Test/") } else { p.to_string() }) == Some(false);
    match id {
        konsole::SpielId::Doom if !DOOM_WAD.iter().any(|p| da(p)) => Some(spieldaten_hinweis(id, false)),
        konsole::SpielId::Quake if !da(QUAKE_PAK) => Some(spieldaten_hinweis(id, false)),
        _ => None,
    }
}

/// NVS-Schlüssel: das Spiel-Programm (Doom/Quake) konnte seine Spieldaten
/// nicht laden (beschädigt, abgeschnitten) und ist in den Desktop zurück –
/// der Desktop zeigt beim Start den Hinweis (`spieldaten_hinweis(id, true)`).
pub const SPIEL_FEHLER_SCHLUESSEL: &str = "spiel_fehler";

/// Hinweis (Titel, Text) zu den Spieldaten von Doom/Quake; `unbrauchbar`:
/// die Datei war da, liess sich aber nicht laden.
pub fn spieldaten_hinweis(id: konsole::SpielId, unbrauchbar: bool) -> (&'static str, String) {
    let (name, datei, ordner) = if id == konsole::SpielId::Quake { ("Quake", "pak0.pak", "quake") } else { ("Doom", "DOOM1.WAD", "doom") };
    if unbrauchbar {
        let text = match kern::sprache::aktuell() {
            kern::sprache::Sprache::Deutsch => format!(
                "{name} konnte {datei} nicht laden (beschädigt oder unvollständig). Shareware von id Software, nicht in ESP32-OS; nur unverändert und kostenlos weitergeben. Datei neu nach ESP32-OS/{ordner}/ auf die SD-Karte legen."
            ),
            kern::sprache::Sprache::Englisch => format!(
                "{name} could not load {datei} (damaged or incomplete). Shareware by id Software, not in ESP32-OS; pass on only unchanged and free of charge. Put the file again in ESP32-OS/{ordner}/ on the SD card."
            ),
        };
        return (kern::sprache::t("Game data unusable", "Spieldaten unbrauchbar"), text);
    }
    let text = match kern::sprache::aktuell() {
        kern::sprache::Sprache::Deutsch => format!(
            "{name} braucht {datei} (Shareware von id Software, nicht in ESP32-OS enthalten; darf nur unverändert und kostenlos weitergegeben werden). Lege die Datei auf die SD-Karte nach ESP32-OS/{ordner}/."
        ),
        kern::sprache::Sprache::Englisch => format!(
            "{name} needs {datei} (shareware by id Software, not included in ESP32-OS; may only be passed on unchanged and free of charge). Put the file on the SD card in ESP32-OS/{ordner}/."
        ),
    };
    (kern::sprache::t("Game data missing", "Spieldaten fehlen"), text)
}

use core::sync::atomic::Ordering::SeqCst as R;

/// Startmenü (Q2.3): Zustand mit atomaren Übergängen statt Raten an
/// Prozessliste und Fenster. Vorher ging beim schnellen Auf und Zu ein Tipp
/// verloren (genau beim Start oder beim Schliessen des Menüs), danach war
/// Auf und Zu vertauscht und das Menü blieb offen.
/// - `MENUE_OFFEN`: das Menü läuft und soll offen bleiben,
/// - `MENUE_ZU_ANGEFORDERT`: der Startknopf will es zu (das Menü sieht es
///   bei seinem nächsten Durchlauf),
/// - `MENUE_SCHLIESST`: es schliesst (oder ist zu) – ein Tipp öffnet neu.
const MENUE_OFFEN: u8 = 1;
const MENUE_ZU_ANGEFORDERT: u8 = 0;
const MENUE_SCHLIESST: u8 = 2;
static MENUE_ZUSTAND: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(MENUE_SCHLIESST);
/// PID des zuletzt gestarteten Menüs (lebt es noch? auch wenn es ohne
/// Rückmeldung endete – Speicher voll, Absturz)
static MENUE_PID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// Der Start des nächsten Menüs kam von `starten` (sonst, z. B. direkt
/// gestartet, soll es offen sein).
static MENUE_ANGEFORDERT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Menü oder Unterordner starten (soll offen sein).
fn menue_starten(ordner: &str) {
    MENUE_ZUSTAND.store(MENUE_OFFEN, R);
    MENUE_ANGEFORDERT.store(true, R);
    let r = kern::datei::starten("/sys/@menu", ordner);
    MENUE_PID.store(if r > 0 { r as u32 } else { 0 }, R);
}

/// Programm starten (wie Funktion 70.7 mit /sys/<name>).
pub fn starten(programm: &str) {
    if programm == "@menu" {
        let pid = MENUE_PID.load(R);
        let lebt = pid != 0 && kern::ende_von(pid).is_none() && kern::liste().iter().any(|p| p.pid == pid && !p.endet);
        let vorher = MENUE_ZUSTAND.load(R);
        if lebt {
            // offen → zu anfordern; zu angefordert, noch nicht gesehen →
            // bleibt doch offen
            if MENUE_ZUSTAND.compare_exchange(MENUE_OFFEN, MENUE_ZU_ANGEFORDERT, R, R).is_ok()
                || MENUE_ZUSTAND.compare_exchange(MENUE_ZU_ANGEFORDERT, MENUE_OFFEN, R, R).is_ok()
            {
                sys::debug_text(&format!("Startknopf: Menü {pid} {vorher} -> {}", MENUE_ZUSTAND.load(R)));
                return;
            }
        }
        // kein Menü, oder es schliesst gerade: neues öffnen
        menue_starten("");
        sys::debug_text(&format!("Startknopf: Menü {pid} ({}) {vorher} -> neu {}", if lebt { "lebt" } else { "weg" }, MENUE_PID.load(R)));
        return;
    }
    match programm {
        // Autopilot: Spiele nur, wenn der Ablauf nach dem Neustart weitermachen
        // kann (Extremtest: Wiederaufsetzpunkte `!weiter`)
        p if p.starts_with("@spiel_")
            && crate::konfig::AUTOPILOT_AKTIV.load(core::sync::atomic::Ordering::Relaxed)
            && !crate::konfig::AUTOPILOT_SPIELE.load(core::sync::atomic::Ordering::Relaxed) =>
        {
            sys::debug_text(&format!("Autopilot: Spielstart {p} unterdrückt"));
        }
        p if p.starts_with("@spiel_") => {
            let id = match &p[7..] {
                "pudding" => konsole::SpielId::Pudding,
                "wuerfelwelt" => konsole::SpielId::Wuerfelwelt,
                "doom" => konsole::SpielId::Doom,
                "quake" => konsole::SpielId::Quake,
                _ => {
                    sys::debug_text(&format!("Start {p}: unbekanntes Spiel"));
                    return;
                }
            };
            // Doom/Quake: Spieldaten sind nicht in ESP32-OS (Auftrag 12.8) –
            // fehlen sie, Hinweis mit Lizenz und Ablageort statt Neustart
            if let Some((titel, text)) = spieldaten_fehlen(id) {
                sys::debug_text(&format!("Spiel {id:?}: Spieldaten fehlen – Hinweis"));
                melden(titel, &text);
                return;
            }
            sys::debug_text(&format!("Spiel starten: {id:?}"));
            crate::konfig::zuletzt_merken(p);
            let _ = crate::konfig::uhr_sichern();
            if let Some(h) = haken() {
                (h.spiel)(id.als_u8());
            }
        }
        "@spiele" => {
            menue_starten("spiele");
        }
        "@touchpad" => {
            let _ = crate::konfig::touchpad_setzen(!sys::eingabe::touchpad());
        }
        "@sperren" => crate::sperre::sperren(),
        "@ruhe" => crate::konfig::RUHE_JETZT.store(true, core::sync::atomic::Ordering::Relaxed),
        "@mehr" => {
            menue_starten("mehr");
        }
        "@system" => {
            menue_starten("system");
        }
        "@netz" => {
            menue_starten("netz");
        }
        "@neustart" => {
            let _ = crate::konfig::uhr_sichern();
            if let Some(h) = haken() {
                (h.neustart)();
            }
        }
        p => {
            let r = kern::datei::starten(&format!("/sys/{p}"), "");
            // Z54: für die Suche (nur Programme aus Menü/Desktop)
            if r >= 0 && !p.starts_with('@') && anwendungen().iter().any(|a| a.programm == p) {
                crate::konfig::zuletzt_merken(p);
            }
            if r < 0 {
                sys::debug_text(&format!("Start {p}: Fehler {}", -r));
                // Q1: sichtbare, verständliche Meldung statt nur im Log
                // (vorher geschah beim Antippen scheinbar nichts)
                let name = anwendungen().into_iter().find(|a| a.programm == p).map_or(p.to_string(), |a| kern::sprache::t(a.titel, a.titel_de).to_string());
                melden(kern::sprache::t("Program not started", "Programm nicht gestartet"), &crate::dateimanager::startfehler(&name, r));
            }
        }
    }
}

// ------------------------------------------------------------ Kontextmenü

/// Kontextmenü (liegt in `kolibri::dialog`, damit auch box_lib es nutzt).
pub use kolibri::dialog::kontextmenue;

// ------------------------------------------------------------ @start

/// Farbe des Startbilds – auch Füllfarbe des Panels beim Einschalten und
/// Hintergrund des Kerns am Board (Q2.2: vorher lila Panel, dann 166 ms
/// hellblauer Kern-Hintergrund 0x3A6EA5 ohne Fenster, dann schwarz, dann
/// dieses Dunkelblau).
pub const START_GRUND: u32 = 0x0E1A2B;

/// Startbild „ESP32-OS“, danach Desktop und Taskleiste.
pub fn start() {
    let (w, h) = bildschirm();
    sys::pruefe_ereignis();
    // Q2.2: Fenster gleich in der Startfarbe (der Kern füllt den neuen
    // Fensterpuffer mit dieser Farbe – vorher schwarz bis zum Rechteck) und
    // vor dem Laden der Einstellungen (das liest den Flash und dauerte am
    // Board über 100 ms, so lange lag kein Fenster auf dem Schirm)
    let hg = START_GRUND;
    sys::fenster((w - 1) as u32, (h - 1) as u32, 0x01_000000 | hg, 0, None);
    sys::fensterebene(2, u32::MAX, 1);
    let logo = symbol(49, 128);
    bild_auf(&logo, (w - 128) / 2, h / 2 - 110, |_, _| hg);
    text_gross((w - 8 * 3 * NAME.len() as i32) / 2, h / 2 + 30, NAME, 0xFFFFFF, 3);
    crate::konfig::laden();
    let unter = kern::sprache::t("KolibriOS native on ESP32-P4", "KolibriOS nativ auf ESP32-P4");
    text((w - 8 * unter.chars().count() as i32) / 2, h / 2 + 90, unter, 0x9FB4D0);
    // O7 (Startzeit): Desktop sofort starten, das Startbild bleibt nur, bis
    // die Symbole gezeichnet sind (vorher fest 1,2 s davor), höchstens 3 s
    let t0 = sys::zeit_ns();
    starten("@icon");
    starten("@tastatur");
    // mindestens 0,5 s (das Startbild blitzt sonst nur auf; am Board dauern
    // die Symbole ohnehin länger)
    while (!ICON_GEZEICHNET.load(core::sync::atomic::Ordering::Relaxed) || sys::zeit_ns() - t0 < 500_000_000) && sys::zeit_ns() - t0 < 3_000_000_000 {
        sys::warten(2);
    }
    // Taskleiste erst jetzt (startet sofort; läge sonst über dem Startbild)
    starten("@taskbar");
    sys::debug_text(&format!("Startbild: Desktop bereit nach {} ms", (sys::zeit_ns() - t0) / 1_000_000));
    // Z51 (Review): mit PIN gleich gesperrt – sonst umginge ein Neustart sie
    crate::sperre::beim_start();
    // Erster Start: Ersteinrichtung (P4)
    if crate::konfig::einrichtung_noetig() {
        sys::debug_text("Ersteinrichtung: startet\n");
        starten("ersteinrichtung");
    } else {
        sys::debug_text("Ersteinrichtung: schon erledigt\n");
    }
}

// ------------------------------------------------------------ @icon

/// Die Symbole des Desktops sind einmal gezeichnet (Startbild darf weg).
static ICON_GEZEICHNET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Zelle 108 px breit: Beschriftung bis 13 Zeichen („Einstellungen“).
const ZELLE_W: i32 = 108;
const ZELLE_H: i32 = 84;
/// Z55: Lage der Desktop-Teile. Ohne Widgets und ohne gespeicherte
/// Anordnung wie früher (Symbole spaltenweise, 108 × 84); sonst das Raster
/// aus `anordnung` (6 × 4 Zellen, Widgets zwei Zellen breit).
pub(crate) enum Lage {
    Alt { zelle_h: i32, zeilen: i32 },
    Frei(crate::anordnung::Anordnung),
}

impl Lage {
    /// Rechteck (x, y, w, h) des `i`-ten Desktop-Programms.
    fn app(&self, i: usize, programm: &str) -> Option<(i32, i32, i32, i32)> {
        match self {
            Lage::Alt { zelle_h, zeilen } => {
                let (sp, ze) = (i as i32 / zeilen, i as i32 % zeilen);
                Some((8 + sp * ZELLE_W, 8 + ze * zelle_h, ZELLE_W, *zelle_h))
            }
            Lage::Frei(a) => {
                let &(t, c, r) = a.teile.iter().find(|t| matches!(t.0, crate::anordnung::Teil::App(p) if p == programm))?;
                Some(crate::anordnung::rechteck(t, c, r))
            }
        }
    }

    /// Kachel-Rechtecke der sichtbaren Widgets (x, y, w, h).
    fn widgets(&self) -> Vec<(crate::widgets::Kachel, (i32, i32, i32, i32))> {
        match self {
            Lage::Alt { .. } => Vec::new(),
            Lage::Frei(a) => a
                .teile
                .iter()
                .filter_map(|&(t, c, r)| match t {
                    crate::anordnung::Teil::Widget(k) => {
                        let (x, y, w, h) = crate::anordnung::rechteck(t, c, r);
                        Some((k, (x + (w - crate::widgets::BREITE) / 2, y + 2, crate::widgets::BREITE, h - 4)))
                    }
                    _ => None,
                })
                .collect(),
        }
    }
}

/// Programme mit Desktop-Symbol (in der Reihenfolge der Liste).
fn desktop_programme() -> Vec<Anwendung> {
    anwendungen().into_iter().filter(|a| a.auf_desktop).collect()
}

/// Anordnung aus Programmen, sichtbaren Widgets und der gespeicherten Lage.
fn anordnung_berechnen(stand: &crate::widgets::Stand) -> crate::anordnung::Anordnung {
    let namen: Vec<&'static str> = desktop_programme().iter().map(|a| a.programm).collect();
    let widgets: Vec<crate::widgets::Kachel> = crate::widgets::kacheln(stand, 0, 1 << 20).into_iter().map(|l| l.0).collect();
    crate::anordnung::Anordnung::berechnen(&namen, &widgets, &crate::anordnung::lesen(&crate::konfig::anordnung()))
}

/// Z55: Lage des Desktops (siehe [`Lage`]). Passen nicht alle Programme
/// ins Raster, bleibt es bei der alten Lage.
pub(crate) fn lage(h: i32, stand: &crate::widgets::Stand) -> Lage {
    let n = desktop_programme().len();
    let widgets = !crate::widgets::kacheln(stand, 0, 1 << 20).is_empty();
    if widgets || !crate::konfig::anordnung().is_empty() {
        let a = anordnung_berechnen(stand);
        if a.teile.iter().filter(|t| matches!(t.0, crate::anordnung::Teil::App(_))).count() == n {
            return Lage::Frei(a);
        }
    }
    Lage::Alt { zelle_h: ZELLE_H, zeilen: ((h - LEISTE_H - 8) / ZELLE_H).max(1) }
}
const SYM: u32 = 48;

/// Senkrechter Verlauf `oben` → `unten` an Zeile `y` von `h`.
fn verlauf(oben: u32, unten: u32, y: i32, h: i32) -> u32 {
    let t = y.clamp(0, h) as u32 * 255 / h.max(1) as u32;
    let mix = |a: u32, b: u32, s: u32| ((a >> s & 255) * (255 - t) + (b >> s & 255) * t) / 255;
    mix(oben, unten, 16) << 16 | mix(oben, unten, 8) << 8 | mix(oben, unten, 0)
}

/// Bild füllend auf w×h skalieren und mittig beschneiden.
pub fn fuellend(b: &Rgba, w: u32, h: u32) -> Rgba {
    let s = (w as f32 / b.w as f32).max(h as f32 / b.h as f32);
    let (sw, sh) = (((b.w as f32 * s).ceil() as u32).max(w), ((b.h as f32 * s).ceil() as u32).max(h));
    let g = kolibri::libimg::skalieren(b, sw, sh, true);
    let (ox, oy) = ((sw - w) / 2, (sh - h) / 2);
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        let z = ((y + oy) * g.w + ox) as usize;
        px.extend(g.px[z..z + w as usize].iter().map(|p| p | 0xFF00_0000));
    }
    Rgba { w, h, px, delay: 0 }
}

/// Z79: wie [`fuellend`], aber gleich als RGB565 und ohne Zwischenbild – das
/// eines Hochformat-Fotos (640 × volle Höhe) sprengte den Heap von `@fotos`.
/// Verkleinern mittelt, Vergrössern glättet.
pub fn fuellend565(b: &Rgba, w: u32, h: u32) -> Vec<u16> {
    let (bw, bh) = (b.w as f32, b.h as f32);
    let schritt = (bw / w as f32).min(bh / h as f32);
    let (qx, qy) = ((bw - w as f32 * schritt) / 2.0, (bh - h as f32 * schritt) / 2.0);
    let punkt = |x: i32, y: i32| b.px[y.clamp(0, b.h as i32 - 1) as usize * b.w as usize + x.clamp(0, b.w as i32 - 1) as usize];
    let mut aus = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let (x0, y0) = (qx + x as f32 * schritt, qy + y as f32 * schritt);
            let mut s = [0f32; 3];
            let mut dazu = |c: u32, g: f32| {
                for (i, s) in s.iter_mut().enumerate() {
                    *s += (c >> (8 * i) & 255) as f32 * g;
                }
            };
            if schritt > 1.0 {
                // höchstens 6 × 6 Stützstellen im Quellfeld
                let n = (schritt.ceil() as i32).clamp(2, 6);
                let g = 1.0 / (n * n) as f32;
                let f = |k: i32| (k as f32 + 0.5) / n as f32 * schritt;
                for j in 0..n {
                    for i in 0..n {
                        dazu(punkt((x0 + f(i)) as i32, (y0 + f(j)) as i32), g);
                    }
                }
            } else {
                let (fx, fy) = (x0 + 0.5 * schritt - 0.5, y0 + 0.5 * schritt - 0.5);
                let (ix, iy) = (fx.floor(), fy.floor());
                let (ax, ay) = (fx - ix, fy - iy);
                for (dx, dy, g) in [(0, 0, (1.0 - ax) * (1.0 - ay)), (1, 0, ax * (1.0 - ay)), (0, 1, (1.0 - ax) * ay), (1, 1, ax * ay)] {
                    dazu(punkt(ix as i32 + dx, iy as i32 + dy), g);
                }
            }
            let k = |i: usize| (s[i] + 0.5) as u32 & 255;
            aus.push(kern::grafik::zu565(k(2) << 16 | k(1) << 8 | k(0)));
        }
    }
    aus
}

/// Hintergrund des Desktops: Verlauf (zeilenweise gezeichnet, ohne Puffer)
/// oder das beim Auswählen vorbereitete Bild (`konfig::HG_DATEI`,
/// Bildschirmgrösse). Fehlt das Bild → blauer Verlauf.
pub enum Grund {
    Verlauf(u32, u32),
    Bild(crate::konfig::Bild565),
}

pub fn hintergrund_grund(hg: &crate::konfig::Hintergrund, w: i32, h: i32) -> Grund {
    use crate::konfig::{Hintergrund, VERLAEUFE};
    let i = match hg {
        Hintergrund::Bild(p) => match crate::konfig::hintergrund_lesen(w as u32, h as u32) {
            Some(b) => return Grund::Bild(b),
            None => {
                sys::debug_text(&format!("Hintergrund {p}: vorbereitetes Bild fehlt\n"));
                0
            }
        },
        Hintergrund::Verlauf(i) => (*i).min(VERLAEUFE.len() - 1),
    };
    Grund::Verlauf(VERLAEUFE[i].2, VERLAEUFE[i].3)
}

/// Hintergrund (Verlauf oder Bild) als RGB565-Puffer w×h – für den Desktop
/// und den Sperrbildschirm (Z56).
pub fn grund_puffer(grund: &Grund, w: i32, h: i32) -> kern::grafik::Puffer {
    let (bw, bh) = (w.max(1) as usize, h.max(1) as usize);
    let mut p = kern::grafik::Puffer::neu(bw, bh, 0);
    match grund {
        Grund::Verlauf(oben, unten) => {
            for y in 0..bh {
                let c = kern::grafik::zu565(verlauf(*oben, *unten, y as i32, h));
                p.px[y * bw..(y + 1) * bw].fill(c);
            }
        }
        Grund::Bild(b) => {
            let n = bw.min(b.w as usize);
            for y in 0..bh.min(b.h as usize) {
                p.px[y * bw..y * bw + n].copy_from_slice(&b.px[y * b.w as usize..y * b.w as usize + n]);
            }
        }
    }
    p
}

/// Z50: Knopf-Kennungen der Widgets (200 + Index in `widgets::ALLE`).
const WIDGET_KNOPF: u32 = 200;

/// Z55: Bildpunkte im Puffer aufhellen (`anteil` von 255 Richtung Weiss).
fn aufhellen(p: &mut kern::grafik::Puffer, x: i32, y: i32, w: i32, h: i32, anteil: u32) {
    let (bw, bh) = (p.w as i32, p.h as i32);
    for yy in y.max(0)..(y + h).min(bh) {
        for xx in x.max(0)..(x + w).min(bw) {
            let i = (yy * bw + xx) as usize;
            let c = kern::grafik::von565(p.px[i]);
            let k = |s: u32| (c >> s & 255) + ((255 - (c >> s & 255)) * anteil / 255);
            p.px[i] = kern::grafik::zu565(k(16) << 16 | k(8) << 8 | k(0));
        }
    }
}

/// Z55: Rahmen (1 px) in den Puffer.
fn rahmen(p: &mut kern::grafik::Puffer, x: i32, y: i32, w: i32, h: i32, farbe: u32) {
    let c = kern::grafik::zu565(farbe);
    let mut z = kern::grafik::Zeichner::neu(p);
    z.fuellen565(x, y, w, 1, c);
    z.fuellen565(x, y + h - 1, w, 1, c);
    z.fuellen565(x, y, 1, h, c);
    z.fuellen565(x + w - 1, y, 1, h, c);
}

/// Desktop zeichnen; true = Widgets sind zu sehen (Z50). `ordnen`: im
/// Modus „Anordnen“ (Z55) mit dem gerade gezogenen Teil – dann Raster und
/// Rahmen statt Knöpfen; der ganze Desktop ist Zeichenfläche (Finger zieht).
fn icon_zeichnen(w: i32, h: i32, grund: &Grund, stand: &crate::widgets::Stand, lage: &Lage, ordnen: Option<Option<usize>>) -> bool {
    use kern::grafik::zu565;
    let t0 = sys::zeit_ns();
    // Ganzer Desktop erst im eigenen Puffer (RGB565 wie der Fensterpuffer),
    // dann in einem Aufruf ins Fenster (O1): jeder Zeichenaufruf wartet sonst
    // auf die Kernsperre, die der Compositor oft hält – am Board 923 ms für
    // Grund, Symbole und Beschriftung. Gleiche Rechnung wie die Aufrufe
    // (Rechteck, Funktion 65 mit 32 bpp, Funktion 4), also gleiche Bildpunkte.
    let (bw, bh) = (w.max(1) as usize, h.max(1) as usize);
    let mut p = grund_puffer(grund, w, h);
    let t_grund = sys::zeit_ns() - t0;
    let (mut t_sym, mut t_misch, mut t_text) = (0u64, 0u64, 0u64);
    let hg_farbe = |x: i32, y: i32| match grund {
        Grund::Verlauf(oben, unten) => verlauf(*oben, *unten, y, h),
        Grund::Bild(b) => kern::grafik::von565(b.px[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize]),
    };
    // Z55: im Modus „Anordnen“ leere Zellen gestrichelt, Teile gerahmt, das
    // gezogene hell hinterlegt
    if let (Some(gezogen), Lage::Frei(a)) = (ordnen, lage) {
        use crate::anordnung::{SPALTEN, ZEILEN, rechteck};
        for c in 0..SPALTEN {
            for r in 0..ZEILEN {
                if a.bei(c, r).is_none() {
                    let (x, y, cw, ch) = rechteck(crate::anordnung::Teil::App(""), c, r);
                    let mut z = kern::grafik::Zeichner::neu(&mut p);
                    let f = zu565(0xC8D4E8);
                    for d in (0..cw - 8).step_by(8) {
                        z.fuellen565(x + 4 + d, y + 2, 4, 1, f);
                        z.fuellen565(x + 4 + d, y + ch - 3, 4, 1, f);
                    }
                    for d in (0..ch - 8).step_by(8) {
                        z.fuellen565(x + 2, y + 4 + d, 1, 4, f);
                        z.fuellen565(x + cw - 3, y + 4 + d, 1, 4, f);
                    }
                }
            }
        }
        for (i, &(t, c, r)) in a.teile.iter().enumerate() {
            let (x, y, cw, ch) = rechteck(t, c, r);
            if Some(i) == gezogen {
                aufhellen(&mut p, x + 2, y + 2, cw - 4, ch - 4, 110);
            }
            rahmen(&mut p, x + 2, y + 2, cw - 4, ch - 4, if Some(i) == gezogen { 0xFFFFFF } else { 0xA8B8D0 });
        }
    }
    let mut knoepfe = Vec::new();
    for (i, a) in desktop_programme().iter().enumerate() {
        let Some((x, y, zw, zh)) = lage.app(i, a.programm) else { continue };
        if ordnen.is_none() {
            knoepfe.push(((x as u32) << 16 | (zw - 1) as u32, (y as u32) << 16 | (zh - 1) as u32, 0x4000_0000 | (10 + i as u32)));
        }
        let z0 = sys::zeit_ns();
        let s = symbol(a.symbol, SYM);
        let z1 = sys::zeit_ns();
        // Alpha über den bekannten Untergrund mischen (wie bild_auf)
        let (sx, sy) = (x + (zw - SYM as i32) / 2, y + 4);
        for yy in 0..s.h as i32 {
            for xx in 0..s.w as i32 {
                let (px, py) = (sx + xx, sy + yy);
                if px < 0 || py < 0 || px >= w || py >= h {
                    continue;
                }
                let q = s.px[(yy as u32 * s.w + xx as u32) as usize];
                let al = q >> 24;
                let u = hg_farbe(px, py);
                let k = |sh: u32| ((q >> sh & 255) * al + (u >> sh & 255) * (255 - al)) / 255;
                p.px[py as usize * bw + px as usize] = zu565(k(16) << 16 | k(8) << 8 | k(0));
            }
        }
        let z2 = sys::zeit_ns();
        // Beschriftung mit Schatten (wie text_schatten, Schrift 8×16 UTF-8)
        let t: String = a.name().chars().take(13).collect();
        let tw = 8 * t.chars().count() as i32;
        let zeichen = kern::schrift::zeichen(t.as_bytes(), kern::schrift::Kodierung::Utf8, false, t.chars().count());
        let mut z = kern::grafik::Zeichner::neu(&mut p);
        for (dx, farbe) in [(1, 0x101010), (0, 0xFF_FFFF)] {
            let c = zu565(farbe);
            kern::schrift::zeichnen(
                &zeichen,
                kern::schrift::Kodierung::Utf8,
                1,
                x + (zw - tw) / 2 + dx,
                y + 8 + SYM as i32 + dx,
                &mut |rx, ry, rw, rh| z.fuellen565(rx, ry, rw, rh, c),
                None,
            );
        }
        t_sym += z1 - z0;
        t_misch += z2 - z1;
        t_text += sys::zeit_ns() - z2;
    }
    // Z50/Z55: Widgets an ihrer Stelle im Raster
    let kacheln = lage.widgets();
    for &(k, (x, y, kw, kh)) in &kacheln {
        let mut z = kern::grafik::Zeichner::neu(&mut p);
        crate::widgets::zeichnen(&mut z, x, 0, stand, &[(k, y, kh)]);
        if ordnen.is_none() {
            let i = crate::widgets::ALLE.iter().position(|&a| a == k).unwrap_or(0) as u32;
            knoepfe.push(((x as u32) << 16 | (kw - 1) as u32, (y as u32) << 16 | (kh - 1) as u32, 0x4000_0000 | (WIDGET_KNOPF + i)));
        }
    }
    let widgets_da = !kacheln.is_empty();
    // Z55: Hinweis unten (deckt nur die Beschriftung der letzten Zeile)
    if ordnen.is_some() {
        let y0 = h - LEISTE_H - 24;
        let mut z = kern::grafik::Zeichner::neu(&mut p);
        z.fuellen565(0, y0, w, 24, zu565(0x1C2838));
        z.fuellen565(0, y0, w, 1, zu565(0x6F8FC0));
        let t = kern::sprache::t("Drag to move  -  tap to finish", "Ziehen: verschieben  -  Tippen: fertig");
        let n = t.chars().count();
        let zeichen = kern::schrift::zeichen(t.as_bytes(), kern::schrift::Kodierung::Utf8, false, n);
        let c = zu565(0xFFFFFF);
        kern::schrift::zeichnen(&zeichen, kern::schrift::Kodierung::Utf8, 1, (w - 8 * n as i32) / 2, y0 + 4, &mut |rx, ry, rw, rh| z.fuellen565(rx, ry, rw, rh, c), None);
    }
    let z_aus = sys::zeit_ns();
    let roh: Vec<u8> = p.px.iter().flat_map(|v| v.to_le_bytes()).collect();
    sys::neuzeichnen(1);
    sys::fenster((w - 1) as u32, (h - 1) as u32, 0x41_000000, 0, None);
    sys::palettenbild(&roh, (bw as u32) << 16 | bh as u32, 0, 16, &[], 0);
    for (kx, ky, id) in knoepfe {
        sys::knopf(kx, ky, id, 0);
    }
    sys::zeichenflaeche_setzen(ordnen.map(|_| (0, 0, w, h - LEISTE_H)));
    sys::neuzeichnen(2);
    ICON_GEZEICHNET.store(true, core::sync::atomic::Ordering::Relaxed);
    sys::debug_text(&format!(
        "@icon: gezeichnet in {} ms (Grund {}, Symbole {}, Mischen {}, Text {}, Ausgabe {})\n",
        (sys::zeit_ns() - t0) / 1_000_000,
        t_grund / 1_000_000,
        t_sym / 1_000_000,
        t_misch / 1_000_000,
        t_text / 1_000_000,
        (sys::zeit_ns() - z_aus) / 1_000_000
    ));
    widgets_da
}

/// Z50: Bildschirm-Mitte der Widget-Kachel `k` (Lage wie beim Zeichnen);
/// `None` ohne Platz oder wenn sie aus ist – für Tests und den Autopiloten.
pub fn widget_mitte(k: crate::widgets::Kachel) -> Option<(i32, i32)> {
    let (_, h) = bildschirm();
    let (_, (x, y, kw, kh)) = lage(h, &crate::widgets::stand()).widgets().into_iter().find(|l| l.0 == k)?;
    Some((x + kw / 2, y + kh / 2))
}

/// Z50: Programm einer Widget-Kachel starten (Akku: Einstellungen, Seite Akku).
fn widget_starten(k: crate::widgets::Kachel) {
    let (p, arg) = k.programm();
    if arg.is_empty() || kern::datei::starten(&format!("/sys/{p}"), arg) < 0 {
        starten(p);
    }
}

/// Bildschirm-Mitte des Desktop-Symbols von `programm` – für Tests und den
/// Autopiloten (Lage wie beim Zeichnen, siehe [`Lage`]).
pub fn symbol_mitte(programm: &str) -> Option<(i32, i32)> {
    let (_, h) = bildschirm();
    let i = desktop_programme().iter().position(|a| a.programm == programm)?;
    let (x, y, zw, zh) = lage(h, &crate::widgets::stand()).app(i, programm)?;
    Some((x + zw / 2, y + zh / 2))
}

/// Z55: Läuft der Modus „Anordnen“? (für Tests)
pub static ORDNEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Z55: Zustand des Modus „Anordnen“.
struct Ordnen {
    a: crate::anordnung::Anordnung,
    /// Laufender Zug: Teil, Griff (Zelle unter dem Finger minus Zelle des
    /// Teils), Ziel, Vorschau (andere Teile schon nachgerückt), Startpunkt,
    /// bewegt.
    zug: Option<Zug>,
    /// Druck auf eine leere Stelle (Tippen dort beendet den Modus).
    leer: Option<(i32, i32)>,
}

struct Zug {
    i: usize,
    griff: i32,
    ziel: (i32, i32),
    vorschau: Option<crate::anordnung::Anordnung>,
    start: (i32, i32),
    bewegt: bool,
}

/// Z55: Modus „Anordnen“ beginnen (aus dem Kontextmenü).
fn ordnen_beginnen(stand: &crate::widgets::Stand) -> Ordnen {
    ORDNEN.store(true, R);
    sys::maske(0x4000_0027);
    // alte Maus-Bits (Druck/Loslassen seit dem letzten Abruf) verwerfen
    let _ = sys::maus(3);
    Ordnen { a: anordnung_berechnen(stand), zug: None, leer: None }
}

/// Z55: Mausereignis im Modus „Anordnen“. Rückgabe: (neu zeichnen, fertig).
fn ordnen_maus(o: &mut Ordnen) -> (bool, bool) {
    use crate::anordnung::zelle;
    let tasten = sys::maus(3);
    let m = sys::maus(1);
    let p = ((m >> 16) as i16 as i32, m as i16 as i32);
    let (unten, neu) = (tasten & 1 != 0, tasten & 1 << 8 != 0);
    let mut neu_zeichnen = false;
    if neu {
        // Review Z55: Loslassen über der Taskleiste kommt hier nie an – ein
        // neuer Druck schliesst den alten Zug ab
        if let Some(z) = o.zug.take() {
            if let Some(v) = z.vorschau.filter(|_| z.bewegt) {
                o.a = v;
                crate::konfig::anordnung_setzen(&o.a.text());
            }
            neu_zeichnen = true;
        }
        o.leer = None;
    }
    // nur ein neuer Druck beginnt (kein Finger, der aus einem Fenster herüberzieht)
    if o.zug.is_none() && o.leer.is_none() && neu {
        // nur, wo der Desktop oben liegt (die Maske meldet auch unter Fenstern)
        if sys::eingabe::zeichenflaeche_bei(p.0, p.1) {
            let (c, r) = zelle(p.0, p.1);
            match o.a.bei(c, r) {
                Some(i) => {
                    let (_, tc, tr) = o.a.teile[i];
                    o.zug = Some(Zug { i, griff: c - tc, ziel: (tc, tr), vorschau: None, start: p, bewegt: false });
                    neu_zeichnen = true;
                }
                None => o.leer = Some(p),
            }
        }
    }
    if let Some(z) = o.zug.as_mut() {
        if (p.0 - z.start.0).abs() + (p.1 - z.start.1).abs() > crate::gesten::SCHWELLE {
            z.bewegt = true;
        }
        if z.bewegt {
            let (c, r) = zelle(p.0, p.1);
            let ziel = (c - z.griff, r);
            if ziel != z.ziel {
                z.ziel = ziel;
                let mut v = o.a.clone();
                z.vorschau = v.verschieben(z.i, ziel.0, ziel.1).then_some(v);
                neu_zeichnen = true;
            }
        }
    }
    if unten {
        return (neu_zeichnen, false);
    }
    // losgelassen
    if let Some(z) = o.zug.take() {
        if !z.bewegt {
            return (true, true);
        }
        if let Some(v) = z.vorschau {
            o.a = v;
            crate::konfig::anordnung_setzen(&o.a.text());
            sys::debug_text(&format!("Desktop angeordnet: {}\n", o.a.text()));
        }
        return (true, false);
    }
    if let Some(s) = o.leer.take() {
        return (false, (p.0 - s.0).abs() + (p.1 - s.1).abs() <= crate::gesten::SCHWELLE);
    }
    (neu_zeichnen, false)
}

/// Z55: Lage zum Zeichnen: im Modus „Anordnen“ die Vorschau des Zugs.
fn ordnen_lage(o: &Ordnen) -> (Lage, Option<usize>) {
    match &o.zug {
        Some(z) => {
            let a = z.vorschau.clone().unwrap_or_else(|| o.a.clone());
            let gezogen = a.teile.iter().position(|t| t.0 == o.a.teile[z.i].0);
            (Lage::Frei(a), gezogen)
        }
        None => (Lage::Frei(o.a.clone()), None),
    }
}

/// Desktop: Hintergrund und Symbole (unterste Ebene).
pub fn icon() {
    let (w, h) = bildschirm();
    sys::maske(0x05);
    let mut erst = true;
    // Hintergrund nur neu berechnen, wenn er sich geändert hat
    let mut bild: Option<(crate::konfig::Hintergrund, Grund)> = None;
    // Z50: Stand der Widgets; jede Sekunde prüfen, bei Änderung neu zeichnen
    let mut stand = crate::widgets::stand();
    let mut widgets_da = false;
    // Z55: Modus „Anordnen“
    let mut ordnen: Option<Ordnen> = None;
    let zeichnen = |bild: &Option<(crate::konfig::Hintergrund, Grund)>, stand: &crate::widgets::Stand, ordnen: &Option<Ordnen>| -> bool {
        let Some((_, b)) = bild else { return false };
        match ordnen {
            Some(o) => {
                let (l, gezogen) = ordnen_lage(o);
                icon_zeichnen(w, h, b, stand, &l, Some(gezogen))
            }
            None => icon_zeichnen(w, h, b, stand, &lage(h, stand), None),
        }
    };
    loop {
        match sys::warte_ereignis_max(100) {
            0 => {
                // Review Z51: auch ohne sichtbare Kachel prüfen (z. B. Wecker
                // eben eingeschaltet → Wecker-Kachel erscheint)
                if crate::widgets::AN.load(R) != 0 || crate::widgets::AN.load(R) != stand.an {
                    if widgets_da {
                        let _ = crate::widgets::wetter_abruf_anstossen();
                    }
                    let s = crate::widgets::stand();
                    if s != stand {
                        stand = s;
                        widgets_da = zeichnen(&bild, &stand, &ordnen);
                    }
                }
            }
            1 => {
                let hg = crate::konfig::hintergrund();
                if bild.as_ref().is_none_or(|(k, _)| *k != hg) {
                    // altes Bild zuerst freigeben (M6: nicht zwei auf einmal)
                    drop(bild.take());
                    let b = hintergrund_grund(&hg, w, h);
                    bild = Some((hg, b));
                }
                stand = crate::widgets::stand();
                widgets_da = zeichnen(&bild, &stand, &ordnen);
                if erst {
                    sys::fensterebene(2, u32::MAX, (-2i32) as u32);
                    erst = false;
                }
            }
            2 => {
                // Esc beendet „Anordnen“ (Tastatur am PC)
                let k = sys::taste();
                if ordnen.is_some() && k & 0xFF == 0 && (k >> 8) & 0xFF == 27 {
                    ordnen = None;
                    ordnen_beenden();
                    widgets_da = zeichnen(&bild, &stand, &ordnen);
                }
            }
            3 => {
                let k = sys::knopf_id();
                let (id, rechts) = (k >> 8, k & 2 != 0);
                if ordnen.is_some() {
                    continue;
                }
                let liste = desktop_programme();
                let wahl = |oeffnen: &str| {
                    // Langer Druck (Rechtsklick): Kontextmenü
                    let m = sys::maus(0);
                    kontextmenue((m >> 16) as i32, (m & 0xFFFF) as i32, &[oeffnen, kern::sprache::t("Arrange desktop", "Desktop anordnen"), kern::sprache::t("Cancel", "Abbrechen")])
                };
                if let Some(&k) = id.checked_sub(WIDGET_KNOPF).and_then(|i| crate::widgets::ALLE.get(i as usize)) {
                    match if rechts { wahl(kern::sprache::t("Open", "Öffnen")) } else { Some(0) } {
                        Some(0) => widget_starten(k),
                        Some(1) => ordnen = Some(ordnen_beginnen(&stand)),
                        _ => {}
                    }
                } else if let Some(a) = id.checked_sub(10).and_then(|i| liste.get(i as usize)) {
                    match if rechts { wahl(kern::sprache::t("Open", "Öffnen")) } else { Some(0) } {
                        Some(0) => starten(a.programm),
                        Some(1) => ordnen = Some(ordnen_beginnen(&stand)),
                        _ => {}
                    }
                }
                if ordnen.is_some() {
                    widgets_da = zeichnen(&bild, &stand, &ordnen);
                }
            }
            6 => {
                let Some(o) = ordnen.as_mut() else { continue };
                let (neu, fertig) = ordnen_maus(o);
                if fertig {
                    ordnen = None;
                    ordnen_beenden();
                }
                if neu || fertig {
                    widgets_da = zeichnen(&bild, &stand, &ordnen);
                }
            }
            _ => {}
        }
    }
}

/// Z55: Modus „Anordnen“ verlassen (Maske wie sonst, keine Zeichenfläche).
fn ordnen_beenden() {
    ORDNEN.store(false, R);
    sys::maske(0x05);
}

// ------------------------------------------------------------ @taskbar

const START_W: i32 = 112;
const FENSTER_W: i32 = 132;
const KNOPF_START: u32 = 2;
const KNOPF_TASTATUR: u32 = 3;
/// Uhr: langer Druck = Bildschirmfoto (P6), kurzer Tipp = Kalender (Z35).
const KNOPF_UHR: u32 = 4;
/// WLAN-Anzeige (W6): öffnet Einstellungen → WLAN.
const KNOPF_WLAN: u32 = 5;
/// Breite der WLAN-Anzeige (Knopf 36 px, Vorschlag 4: vorher 32).
const WLAN_W: i32 = 40;

/// WLAN-Zustand für die Taskleiste: 0 = kein WLAN, sonst Bit 0 = vorhanden,
/// 1 = verbunden, 2 = verbindet, 3..5 = Balken.
pub fn wlan_stand() -> u32 {
    if !kern::wlan::vorhanden() {
        return 0;
    }
    let z = kern::wlan::zustand();
    1 | u32::from(z.verbunden) << 1 | u32::from(z.verbindet) << 2 | u32::from(kern::wlan::balken(z.rssi)) << 3
}
const KNOPF_FENSTER: u32 = 100;
/// Z18: „+N“ – mehr Fenster als Platz; jeder Tipp holt das nächste davon.
pub const KNOPF_MEHR: u32 = 6;

/// Breite der Akkuanzeige in der Taskleiste.
const AKKU_W: i32 = 62;

/// Schmalster Eintrag eines Fensters in der Taskleiste (Q2.3).
const FENSTER_MIN_W: i32 = 56;

/// Breite eines Fenstereintrags bei `anzahl` Fenstern und `frei` Pixeln.
fn eintrag_breite(frei: i32, anzahl: usize) -> i32 {
    (frei / anzahl.max(1) as i32).clamp(FENSTER_MIN_W, FENSTER_W)
}

/// Mitte des Eintrags `i` von `anzahl` Fenstern in der Taskleiste (Tests,
/// Autopilot; ohne Akku, mit WLAN-Anzeige wie am Board).
pub fn fenster_eintrag_mitte(i: usize, anzahl: usize) -> (i32, i32) {
    let (w, h) = bildschirm();
    let fw = eintrag_breite(w - START_W - (64 + 48 + WLAN_W), anzahl);
    (START_W + 4 + i as i32 * fw + (fw - 6) / 2, h - LEISTE_H / 2)
}

/// Zeichnet die Leiste; liefert alle Fenster der Liste und die Slots der
/// Fenster ohne eigenen Eintrag (hinter „+N“).
/// `symbole`: schon entpackte 20-px-Programmsymbole (Index, Bild) im Heap
/// der Taskleiste – höchstens eines je Programm.
fn leiste_zeichnen(w: i32, y0: i32, eigen: u32, symbole: &mut Vec<(usize, Rgba)>) -> (Vec<kern::fenster::FensterInfo>, Vec<usize>) {
    let bg = farbe(0); // taskbar (dtp)
    let tf = farbe(1); // taskbar_text
    sys::neuzeichnen(1);
    sys::fenster((w - 1) as u32, (y0 as u32) << 16 | (LEISTE_H - 1) as u32, 0x01_000000, 0, None);
    sys::rechteck(w as u32, LEISTE_H as u32, bg);
    sys::rechteck(w as u32, 1, 0xFFFFFF & (bg | 0x303030));
    // Start
    sys::knopf(2 << 16 | (START_W - 4) as u32, 3 << 16 | (LEISTE_H - 7) as u32, KNOPF_START, 0x3A7AC0);
    bild_auf(&symbol(49, 28), 8, 6, |_, _| 0x3A7AC0);
    text(40, (LEISTE_H - 16) / 2, NAME, 0xFFFFFF);
    // Fenster der Programme
    // ohne Dienste, deren Fenster noch den Programmnamen tragen („@icon“,
    // bevor es auf die unterste Ebene geht – sonst beim Start kurz sichtbar)
    // Q2.3: auch ohne das Startmenü (es ist kein Programm) und in fester
    // Reihenfolge nach dem Start – nach der Stapelreihenfolge sprangen die
    // Einträge bei jedem Wechsel, derselbe Tipp traf ein anderes Programm
    let menue: Vec<u32> = kern::liste().iter().filter(|p| p.name == "@menu").map(|p| p.pid).collect();
    let mut liste: Vec<_> =
        sys::fenster_liste().into_iter().filter(|f| f.ebene == 0 && f.pid != eigen && !f.titel.starts_with('@') && !menue.contains(&f.pid)).collect();
    liste.sort_by_key(|f| (f.pid, f.tid));
    // Symbol je Programm (schmale Einträge zeigen es statt langer Titel)
    let programme = kern::liste();
    let anw = anwendungen();
    let symbol_von = |pid: u32| {
        let name = programme.iter().find(|p| p.pid == pid).map(|p| p.name)?;
        anw.iter().find(|a| a.programm == name).map(|a| a.symbol)
    };
    // Akkustand (nur wenn die Firmware misst, siehe board.rs) links neben
    // dem Tastaturknopf
    let akku = crate::konfig::AKKU.load(core::sync::atomic::Ordering::Relaxed);
    // WLAN-Anzeige (W6) links davon, wenn es WLAN gibt
    let wlan = wlan_stand();
    // Akku 62 px: Symbol 28 + „100%“ 32 (mit 56 verdeckte der Tastaturknopf
    // das „%“)
    let rechts = 64 + 48 + if akku <= 100 { AKKU_W } else { 0 } + if wlan != 0 { WLAN_W } else { 0 };
    // Q2.3: Einträge schmaler, wenn mehr Fenster offen sind (vorher passten
    // bei 640 px nur zwei – ein drittes Fenster war nicht erreichbar)
    let fw = eintrag_breite(w - START_W - rechts, liste.len());
    let platz = ((w - START_W - rechts) / fw).max(0) as usize;
    // Z18: passen nicht alle, wird der letzte Platz „+N“ (vorher hatten die
    // übrigen Fenster gar keinen Eintrag – minimiert waren sie verloren)
    let sichtbar = if liste.len() > platz { platz.saturating_sub(1) } else { platz };
    for (i, f) in liste.iter().take(sichtbar).enumerate() {
        let x = START_W + 4 + i as i32 * fw;
        // Vorschlag 11: aktiv deutlich heller mit weissem Streifen unten,
        // minimiert mit gedämpfter Schrift
        let c = if f.aktiv { 0x7E93C0 } else if f.minimiert { 0x3E4A63 } else { 0x4E5A75 };
        // Knopf nach dem Fenster-Slot, nicht nach der Stelle in der Liste: ein
        // Tipp während des Neuzeichnens trifft sonst bei gleichzeitig
        // geschlossenem Fenster das nächste (Review Q2, Befund 6)
        sys::knopf((x as u32) << 16 | (fw - 6) as u32, 3 << 16 | (LEISTE_H - 7) as u32, KNOPF_FENSTER + f.slot as u32, c);
        if f.aktiv {
            sys::rechteck(((x + 2) as u32) << 16 | (fw - 9) as u32, ((LEISTE_H - 7) as u32) << 16 | 2, 0xFFFFFF);
        }
        let farbe = if f.minimiert && !f.aktiv { 0xA0A8B8 } else { tf };
        // Vorschlag 4: schmale Einträge (viele Fenster) mit Programmsymbol
        // und den ersten Buchstaben – „Cal..“ und „Cal..“ waren nicht zu
        // unterscheiden
        let mut tx = x + 6;
        if fw < 80 {
            if let Some(s) = symbol_von(f.pid) {
                // eigener Heap: kein weiterer Eintrag im gemeinsamen
                // Zwischenspeicher je Programm (System-Heap); einmal
                // entpackt bleibt es in der Taskleiste (Review Z26)
                if !symbole.iter().any(|(i, _)| *i == s) {
                    symbole.push((s, symbol_eigen(s, 20)));
                }
                if let Some((_, b)) = symbole.iter().find(|(i, _)| *i == s) {
                    bild_auf(b, x + 4, (LEISTE_H - 20) / 2, |_, _| c);
                }
                tx = x + 26;
            }
        }
        // Q1: zu lange Titel mit „..“ statt hart abgeschnitten (neben dem
        // Symbol nur die ersten Buchstaben, ohne „..“)
        let max = ((x + fw - 8 - tx) / 8).max(1) as usize;
        let t: String = if f.titel.chars().count() <= max {
            f.titel.clone()
        } else if tx > x + 6 || max < 3 {
            f.titel.chars().take(max).collect()
        } else {
            f.titel.chars().take(max - 2).collect::<String>() + ".."
        };
        text(tx, (LEISTE_H - 16) / 2, &t, farbe);
    }
    let verdeckt: Vec<usize> = liste.iter().skip(sichtbar).map(|f| f.slot).collect();
    if !verdeckt.is_empty() && platz > 0 {
        let x = START_W + 4 + sichtbar as i32 * fw;
        let c = if liste.iter().skip(sichtbar).any(|f| f.aktiv) { 0x7887A6 } else { 0x4E5A75 };
        sys::knopf((x as u32) << 16 | (fw - 6) as u32, 3 << 16 | (LEISTE_H - 7) as u32, KNOPF_MEHR, c);
        text(x + 6, (LEISTE_H - 16) / 2, &format!("+{}", verdeckt.len()), tf);
    }
    if wlan != 0 {
        let x = w - rechts + 2;
        sys::knopf((x as u32) << 16 | (WLAN_W - 4) as u32, 3 << 16 | (LEISTE_H - 7) as u32, KNOPF_WLAN | 0x4000_0000, 0);
        let (verbunden, verbindet, balken) = (wlan & 2 != 0, wlan & 4 != 0, (wlan >> 3 & 7) as u8);
        for i in 0..4u8 {
            let bh = 6 + i32::from(i) * 4;
            let c = if verbunden && i < balken {
                0xFFFFFF
            } else if verbindet {
                0xC8B060
            } else {
                0x6A7488
            };
            sys::rechteck(((x + 8 + i32::from(i) * 6) as u32) << 16 | 4, ((32 - bh) as u32) << 16 | bh as u32, c);
        }
        if !verbunden && !verbindet {
            // getrennt: kleines rotes Kreuz
            for d in 0..7 {
                sys::rechteck(((x + 24 + d) as u32) << 16 | 1, ((10 + d) as u32) << 16 | 1, 0xE04040);
                sys::rechteck(((x + 30 - d) as u32) << 16 | 1, ((10 + d) as u32) << 16 | 1, 0xE04040);
            }
        }
    }
    if akku <= 100 {
        let ax = w - rechts + 4 + if wlan != 0 { WLAN_W } else { 0 };
        let c = if akku < 20 { 0xE04040 } else { 0x60D070 };
        sys::rechteck((ax as u32) << 16 | 22, 16 << 16 | 14, 0xD0D0D0);
        sys::rechteck(((ax + 22) as u32) << 16 | 2, 20 << 16 | 6, 0xD0D0D0);
        sys::rechteck(((ax + 1) as u32) << 16 | 20, 17 << 16 | 12, bg);
        sys::rechteck(((ax + 2) as u32) << 16 | (u32::from(akku) * 18 / 100).max(1), 18 << 16 | 10, c);
        let p = format!("{akku}%");
        text(ax + 28, (LEISTE_H - 16) / 2, &p, tf);
    }
    // Bildschirmtastatur ein/aus
    let kx = w - rechts + 2 + if akku <= 100 { AKKU_W } else { 0 } + if wlan != 0 { WLAN_W } else { 0 };
    sys::knopf((kx as u32) << 16 | 42, 3 << 16 | (LEISTE_H - 7) as u32, KNOPF_TASTATUR, 0x4E5A75);
    bild_auf(&symbol(118, 28), kx + 8, 6, |_, _| 0x4E5A75);
    // Uhr (unsichtbarer Knopf: langer Druck = Bildschirmfoto, Tipp = Kalender)
    sys::knopf(((w - 8 * 5 - 16) as u32) << 16 | (8 * 5 + 14) as u32, 3 << 16 | (LEISTE_H - 7) as u32, KNOPF_UHR | 0x4000_0000, 0);
    let z = sys::uhrzeit();
    let bcd = |v: u32| (v >> 4) * 10 + (v & 15);
    let uhr = format!("{:02}:{:02}", bcd(z & 0xFF), bcd(z >> 8 & 0xFF));
    text(w - 8 * 5 - 12, (LEISTE_H - 16) / 2, &uhr, tf);
    sys::neuzeichnen(2);
    (liste, verdeckt)
}

/// Taskleiste: immer oben, Arbeitsfläche ohne Leiste.
pub fn taskbar() {
    let (w, h) = bildschirm();
    let y0 = h - LEISTE_H;
    let eigen = kern::eigene_pid().unwrap_or(0);
    sys::maske(0x07);
    // Arbeitsfläche (48.6): maximierte Fenster lassen die Leiste frei
    sys::stil(6, (w - 1) as u32, (y0 - 1) as u32, &mut []);
    let mut liste = Vec::new();
    let mut verdeckt: Vec<usize> = Vec::new();
    let mut erst = true;
    let mut letzte = (u32::MAX, Vec::new());
    let mut symbole: Vec<(usize, Rgba)> = Vec::new();
    // S1: Änderungen der Fensterliste sofort (Ereignis statt Abfrage)
    sys::fensterliste_beobachten();
    loop {
        let e = sys::warte_ereignis_max(50);
        // Wecker der Uhr (A3) – klingelt auch, wenn die Uhr nicht offen ist
        crate::uhr::wecker_pruefen();
        // Z60: Termin-Erinnerungen (liest die Datei einmal je Minute)
        crate::termine::pruefen();
        // Z78: Sicherung auf die SD-Karte (startet nur ein Programm)
        crate::sicherung::automatisch();
        // Uhrzeit 0x00SSMMHH: nur Stunden und Minuten zählen
        let stand = (
            sys::uhrzeit() & 0xFFFF | u32::from(crate::konfig::AKKU.load(core::sync::atomic::Ordering::Relaxed)) << 16 | wlan_stand() << 24,
            // Extremtest 06.12.: der ganze Stand je Fenster – eine Summe sah
            // nicht, welches Fenster aktiv ist (nach einem Wechsel galt das
            // vorige noch als aktiv, sein Eintrag minimierte statt nach vorn)
            sys::fenster_liste().iter().map(|f| (f.slot, f.aktiv, f.minimiert)).collect::<Vec<_>>(),
        );
        match e {
            1 => {
                (liste, verdeckt) = leiste_zeichnen(w, y0, eigen, &mut symbole);
                // S1-Messung: Eintrag gezeichnet – wie lange nach der
                // Änderung der Fensterliste (Log, am Board ausgewertet)
                let m = kern::fenster::LISTE_GEAENDERT_MS.swap(0, core::sync::atomic::Ordering::Relaxed);
                if m != 0 && !erst {
                    let jetzt = (sys::zeit_ns() / 1_000_000) as u32 | 1;
                    sys::debug_text(&format!("Taskleiste: Eintrag {} ms nach der Fensteränderung\n", jetzt.wrapping_sub(m)));
                }
                if erst {
                    sys::fensterebene(2, u32::MAX, 1);
                    erst = false;
                }
            }
            3 => {
                let k = sys::knopf_id();
                let (id, rechts) = (k >> 8, k & 2 != 0);
                match id {
                    KNOPF_START => starten("@menu"),
                    KNOPF_TASTATUR => sys::tastatur_umschalten(),
                    // langer Druck auf die Uhr = Bildschirmfoto
                    KNOPF_UHR if rechts => starten("@screenshot"),
                    // kurzer Tipp: Kalender – ist er schon offen, nach vorne
                    KNOPF_UHR => {
                        // am Programm erkannt, nicht am Titel (der hängt an
                        // der Sprache beim letzten Zeichnen)
                        let pids: Vec<u32> = kern::liste().into_iter().filter(|p| p.name == "kalender" && !p.endet).map(|p| p.pid).collect();
                        match sys::fenster_liste().into_iter().find(|f| pids.contains(&f.pid)) {
                            Some(f) => {
                                sys::minimieren(2, f.slot as u32);
                            }
                            None => starten("kalender"),
                        }
                    }
                    KNOPF_WLAN => {
                        let _ = kern::datei::starten("/sys/einstellungen", "wifi");
                    }
                    KNOPF_MEHR => {
                        // nach dem aktiven der verdeckten Fenster das nächste
                        // (reihum), sonst das erste
                        let jetzt = sys::fenster_liste();
                        let aktiv = verdeckt.iter().position(|&s| jetzt.iter().any(|f| f.slot == s && f.aktiv && !f.minimiert));
                        let n = verdeckt.len();
                        if let Some(&slot) = (0..n).map(|k| &verdeckt[(aktiv.map_or(0, |a| a + 1) + k) % n]).find(|&&s| jetzt.iter().any(|f| f.slot == s)) {
                            sys::minimieren(2, slot as u32);
                        }
                    }
                    id if id >= KNOPF_FENSTER => {
                        // aktiv → minimieren, sonst nach vorne – nach dem
                        // Stand von jetzt, nicht dem der letzten Zeichnung
                        if liste.iter().any(|f| f.slot as u32 == id - KNOPF_FENSTER)
                            && let Some(f) = sys::fenster_liste().into_iter().find(|f| f.slot as u32 == id - KNOPF_FENSTER)
                        {
                            sys::minimieren(if f.aktiv && !f.minimiert { 0 } else { 2 }, f.slot as u32);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if stand != letzte {
            letzte = stand;
            (liste, verdeckt) = leiste_zeichnen(w, y0, eigen, &mut symbole);
        }
    }
}

// ------------------------------------------------------------ @menu

const ZEILE_M: i32 = 44;

/// Gehört ins Startmenü-Ordner „Spiele“: die Vollbild-Spiele (Start per
/// Neustart) und die Fenster-Spiele Zahlenschieber und Minenfeld.
fn ist_spiel(programm: &str) -> bool {
    programm.starts_with("@spiel_") || matches!(programm, "zahlenschieber" | "minenfeld" | "sudoku" | "vier" | "schlange" | "paare" | "solitaer" | "schach")
}

/// Z58: Netzwerk-Programme stehen im Unterordner „Netzwerk...“ von „Mehr
/// Programme“ (sonst wird der Ordner höher als der Bildschirm).
fn ist_netz(programm: &str) -> bool {
    matches!(programm, "wlananalyse" | "netzwerk" | "wol" | "dateiserver" | "meshtastic" | "radio" | "fern" | "http_tcp_demo" | "netz_laden")
}

/// Weg vom Hauptmenü in den Ordner `ordner`: (Ordner, Eintrag) zum
/// Antippen – „netz“ liegt in „Mehr Programme“ (für Tests, Autopilot).
pub fn ordner_weg(ordner: &str) -> Vec<(&'static str, &'static str)> {
    match ordner {
        "" => vec![],
        "netz" => vec![("", "@mehr"), ("mehr", "@netz")],
        "mehr" => vec![("", "@mehr")],
        "system" => vec![("", "@system")],
        _ => vec![("", "@spiele")],
    }
}

/// Alle Ordner des Startmenüs.
pub const ORDNER: [&str; 5] = ["", "mehr", "spiele", "netz", "system"];

/// Einträge des Startmenüs (Name, Programm, Symbol). `ordner`: "" = das
/// Hauptmenü, "mehr" = Programme ohne Desktop-Symbol (Beispiele), "system" =
/// Task-Manager, Bildschirmfoto, Touchpad-Modus, Neustart, "spiele" = die Spiele. Das
/// Hauptmenü bleibt so bei höchstens 15 Einträgen (3 Spalten × 5 Zeilen über
/// der Taskleiste).
fn menue_eintraege(ordner: &str) -> Vec<(String, &'static str, usize)> {
    let alle = anwendungen();
    let eintrag = |a: &Anwendung| (a.name().to_string(), a.programm, a.symbol);
    // Programme mit Desktop-Symbol, die nicht mehr ins Hauptmenü passen,
    // stehen vorne im Ordner „Mehr Programme“ (Desktop-Symbol bleibt)
    let (haupt, ueberlauf) = hauptmenue_programme(&alle);
    match ordner {
        "mehr" => {
            let mut v: Vec<_> = ueberlauf.iter().map(|a| eintrag(a)).chain(alle.iter().filter(|a| !a.auf_desktop && !ist_spiel(a.programm) && !ist_netz(a.programm)).map(eintrag)).collect();
            if alle.iter().any(|a| !a.auf_desktop && ist_netz(a.programm)) {
                v.push((kern::sprache::t("Network...", "Netzwerk...").into(), "@netz", 33));
            }
            v
        }
        "netz" => alle.iter().filter(|a| !a.auf_desktop && ist_netz(a.programm)).map(eintrag).collect(),
        "spiele" => alle.iter().filter(|a| ist_spiel(a.programm)).map(eintrag).collect(),
        "system" => vec![
            (kern::sprache::t("Task manager", "Task-Manager").into(), "taskmanager", 57),
            (kern::sprache::t("Screenshot", "Bildschirmfoto").into(), "@screenshot", 70),
            (if sys::eingabe::touchpad() { kern::sprache::t("Touchpad mode off", "Touchpad-Modus aus") } else { kern::sprache::t("Touchpad mode on", "Touchpad-Modus ein") }.into(), "@touchpad", 54),
            // Z67: jederzeit in den Sperrbildschirm
            (kern::sprache::t("Lock", "Sperren").into(), "@sperren", 132),
            // Z54: Neustart hier (im Hauptmenü steht dafür „Suchen...“)
            (kern::sprache::t("Restart", "Neustart").into(), "@neustart", 12),
        ],
        _ => {
            // Z54: Suche zuerst
            let mut eintraege: Vec<(String, &'static str, usize)> = vec![(kern::sprache::t("Search...", "Suchen...").into(), "@suche", 131)];
            eintraege.extend(haupt.iter().map(|a| eintrag(a)));
            if alle.iter().any(|a| ist_spiel(a.programm)) {
                eintraege.push((kern::sprache::t("Games...", "Spiele...").into(), "@spiele", 35));
            }
            if !eintraege.iter().any(|e| e.1 == "info") {
                eintraege.push((format!("{} {NAME}", kern::sprache::t("About", "Über")), "info", 113));
            }
            if !ueberlauf.is_empty() || alle.iter().any(|a| !a.auf_desktop && !ist_spiel(a.programm)) {
                eintraege.push((kern::sprache::t("More programs...", "Mehr Programme...").into(), "@mehr", 2));
            }
            eintraege.push((kern::sprache::t("System...", "System...").into(), "@system", 6));
            eintraege.push((kern::sprache::t("Sleep", "Ruhezustand").into(), "@ruhe", 76));
            eintraege
        }
    }
}

/// Höchstens so viele Einträge hat das Hauptmenü (3 Spalten × 5 Zeilen
/// über der Taskleiste; mit einer sechsten Zeile reicht es bis an den
/// oberen Rand und deckt alles zu).
pub const MENUE_MAX: usize = 15;

/// Programme mit Desktop-Symbol für das Hauptmenü und der Überlauf, der
/// in „Mehr Programme“ wandert (feste Einträge: Suchen, Spiele, Über, Mehr,
/// System, Ruhezustand; Neustart steht unter System).
fn hauptmenue_programme(alle: &[Anwendung]) -> (Vec<&Anwendung>, Vec<&Anwendung>) {
    let mut progs: Vec<&Anwendung> = alle.iter().filter(|a| a.auf_desktop && !ist_spiel(a.programm)).collect();
    let fest = |progs: &[&Anwendung], ueberlauf: bool| {
        3 + usize::from(alle.iter().any(|a| ist_spiel(a.programm)))
            + usize::from(!progs.iter().any(|a| a.programm == "info"))
            + usize::from(ueberlauf || alle.iter().any(|a| !a.auf_desktop && !ist_spiel(a.programm)))
    };
    if progs.len() + fest(&progs, false) <= MENUE_MAX {
        return (progs, Vec::new());
    }
    let platz = MENUE_MAX.saturating_sub(fest(&progs, true)).min(progs.len());
    let ueberlauf = progs.split_off(platz);
    (progs, ueberlauf)
}

/// Aufbau des Startmenüs: (Zeilen, Spaltenbreite, Breite, Höhe, y des
/// Fensters). Bis 6 Einträge eine Spalte, bis 10 zwei, darüber drei
/// schmalere (höchstens 5 Zeilen passen über die Taskleiste).
fn menue_aufbau(n: usize, skin: i32) -> (i32, i32, i32, i32, i32) {
    let (_, h) = bildschirm();
    let spalten = match n {
        0..=6 => 1,
        7..=10 => 2,
        _ => 3,
    };
    let sw = if spalten == 3 { 210 } else { 230 };
    let zeilen = n.div_ceil(spalten) as i32;
    let mw = sw * spalten as i32 + 10;
    let mh = (skin + 5 + zeilen * ZEILE_M + 10).min(h - LEISTE_H);
    (zeilen, sw, mw, mh, h - LEISTE_H - mh)
}

/// Bildschirm-Mitte des Eintrags `programm` im Hauptmenü bzw. im Ordner
/// (`menue_eintrag_mitte_in("system", …)`) – für Tests und den Autopiloten,
/// damit neue Programme sie nicht verschieben.
pub fn menue_eintrag_mitte(programm: &str) -> Option<(i32, i32)> {
    menue_eintrag_mitte_in("", programm)
}

/// Wie [`menue_eintrag_mitte`], im Ordner `ordner` ("", "mehr", "system",
/// "spiele", "netz").
pub fn menue_eintrag_mitte_in(ordner: &str, programm: &str) -> Option<(i32, i32)> {
    let eintraege = menue_eintraege(ordner);
    let i = eintraege.iter().position(|e| e.1 == programm)? as i32;
    let skin = sys::stil(4, 0, 0, &mut []).0 as i32;
    let (zeilen, sw, _, _, my) = menue_aufbau(eintraege.len(), skin);
    let (sp, ze) = (i / zeilen, i % zeilen);
    Some((5 + 2 + sp * sw + (sw - 5) / 2, my + skin + 2 + ze * ZEILE_M + (ZEILE_M - 3) / 2))
}

/// Startmenü: Programme mit Symbol, „Über ESP32-OS“, Spielekonsole, Neustart.
pub fn menu() {
    // Parameter: Ordner („mehr“: Programme ohne Desktop-Symbol, „system“,
    // „spiele“)
    let eintraege = menue_eintraege(&kern::argumente());
    let skin = sys::stil(4, 0, 0, &mut []).0 as i32;
    let (zeilen, sw, mw, mh, my) = menue_aufbau(eintraege.len(), skin);
    sys::maske(0x07);
    let zeichnen = || {
        sys::neuzeichnen(1);
        sys::fenster((mw - 1) as u32, (my as u32) << 16 | (mh - 1) as u32, 0x33 << 24 | 0xF4F4F4, 0, Some(NAME));
        for (i, (t, _, s)) in eintraege.iter().enumerate() {
            let (sp, ze) = (i as i32 / zeilen, i as i32 % zeilen);
            let (x, y) = (2 + sp * sw, 2 + ze * ZEILE_M);
            sys::knopf((x as u32) << 16 | (sw - 5) as u32, (y as u32) << 16 | (ZEILE_M - 3) as u32, 10 + i as u32, 0xF4F4F4);
            bild_auf(&symbol(*s, 32), x + 6, y + (ZEILE_M - 32) / 2 - 1, |_, _| 0xF4F4F4);
            text(x + 46, y + (ZEILE_M - 16) / 2 - 1, t, 0x101010);
            // UI: Ordner („Spiele...“, „System...“) mit Pfeil nach rechts
            if matches!(eintraege[i].1, "@spiele" | "@mehr" | "@system" | "@netz") {
                crate::pfeil_rechts(x + sw - 18, y + (ZEILE_M - 3) / 2, 0x707070);
            }
        }
        sys::neuzeichnen(2);
    };
    let eigen = kern::eigene_tid();
    let mut gezeigt = false;
    // Fenster, deren Aktivierung ohne Tipp schon einmal abgewehrt wurde
    let mut abgewehrt: Vec<(usize, u32)> = Vec::new();
    // letzter Druck (globaler Tastenzustand, auch auf der Taskleiste)
    let mut letzter_druck: Option<u64> = None;
    // Taste beim Start als gedrückt annehmen: der Tipp auf den Startknopf
    // hält sie oft noch – erst ein neuer Druck zählt
    let mut war_unten = true;
    // direkt gestartet (nicht über den Startknopf): soll offen sein
    if !MENUE_ANGEFORDERT.swap(false, R) {
        MENUE_ZUSTAND.store(MENUE_OFFEN, R);
        if let Some(pid) = kern::eigene_pid() {
            MENUE_PID.store(pid, R);
        }
    }
    loop {
        // Startknopf noch einmal gedrückt: zu (atomar – ein Tipp genau jetzt
        // findet „schliesst“ und öffnet ein neues Menü)
        if MENUE_ZUSTAND.compare_exchange(MENUE_ZU_ANGEFORDERT, MENUE_SCHLIESST, R, R).is_ok() {
            return;
        }
        match sys::warte_ereignis_max(10) {
            1 => {
                zeichnen();
                gezeigt = true;
            }
            3 => {
                let id = sys::knopf_id() >> 8;
                if id == 1 {
                    MENUE_ZUSTAND.store(MENUE_SCHLIESST, R);
                    return;
                }
                if let Some((_, p, _)) = id.checked_sub(10).and_then(|i| eintraege.get(i as usize)) {
                    // erst zu, dann starten (ein Unterordner öffnet neu)
                    MENUE_ZUSTAND.store(MENUE_SCHLIESST, R);
                    starten(p);
                    return;
                }
            }
            _ => {}
        }
        // Bits 0–4: Tasten jetzt (global, auch Taskleiste), Bit 8: Druck seit
        // dem letzten Abruf (an alle Programme ausser bei Ebene ≥ 1)
        let maus = sys::maus(3);
        let unten = maus & 1 != 0;
        if (unten && !war_unten) || maus & 1 << 8 != 0 {
            letzter_druck = Some(sys::zeit_ns());
        }
        war_unten = unten;
        // Tipp neben das Menü (auch auf den Desktop, Ebene −1, der nie aktiv
        // wird): zu. Die Taskleiste nicht – dort schaltet der Startknopf das
        // Menü selbst, Einträge aktivieren ein Fenster (unten).
        if maus & 1 << 8 != 0 && gezeigt {
            let p = sys::maus(0);
            let (x, y) = ((p >> 16) as i32, (p & 0xFFFF) as i32);
            let (_, sh) = bildschirm();
            let im_menue = x < mw && y >= my && y < my + mh;
            if y < sh - LEISTE_H && !im_menue {
                sys::debug_text("Startmenü: zu, Tipp daneben");
                MENUE_ZUSTAND.store(MENUE_SCHLIESST, R);
                return;
            }
        }
        // Menü schliesst, sobald etwas anderes angetippt wird
        let aktiv = sys::system(7, 0);
        if gezeigt && eigen.is_some_and(|t| sys::system(21, t) != aktiv) && sys::fenster_liste().iter().any(|f| f.aktiv) {
            let liste = sys::fenster_liste();
            let Some(f) = liste.iter().find(|f| f.aktiv) else { continue };
            // Fokuswechsel ohne Tipp in den letzten 500 ms kommt nicht vom
            // Nutzer (neues Fenster eines langsam startenden Programms, oder
            // ein Programm holt sich nach vorn): Menü einmal je Fenster
            // wieder nach vorn, offen lassen. Extremtest X4: die Bild-Demo
            // wurde 77 ms nach dem Öffnen aktiv und schloss das Menü.
            let vom_nutzer = letzter_druck.is_some_and(|t| sys::zeit_ns().saturating_sub(t) < 500_000_000);
            if !vom_nutzer && !abgewehrt.contains(&(f.slot, f.pid)) {
                abgewehrt.push((f.slot, f.pid));
                sys::debug_text(&format!("Startmenü: {} wurde ohne Tipp aktiv – Menü bleibt vorn", f.titel));
                if let Some(t) = eigen {
                    sys::system(3, sys::system(21, t));
                }
                continue;
            }
            // im Log, welches Fenster den Fokus nahm
            sys::debug_text(&format!("Startmenü: zu, aktiv wurde {} (Slot {}, Ebene {})", f.titel, f.slot, f.ebene));
            MENUE_ZUSTAND.store(MENUE_SCHLIESST, R);
            return;
        }
    }
}

// ------------------------------------------------------------ @meldung

/// Meldungsdialog starten (Titel, Text); eigenes Programm, damit er auch
/// erscheint, wenn der Absender nicht mehr läuft.
pub fn melden(titel: &str, text: &str) {
    let a: String = format!("{titel}\n{text}").chars().take(250).collect();
    let r = kern::datei::starten("/sys/@meldung", &a);
    if r < 0 {
        sys::debug_text(&format!("Meldung: Fehler {}", -r));
    }
}

/// Meldungsdialog (Parameter: „Titel\nText“), OK per Touch.
/// Text einer Meldung auf Zeilen zu höchstens 38 Zeichen (320 px bei 8×16)
/// umbrechen; Wörter über 38 Zeichen (Pfade, Panikmeldungen) werden hart
/// geteilt, mehr als `max` Zeilen enden mit „..“ (das Fenster bliebe sonst
/// nicht im Bild).
pub fn meldung_zeilen(inhalt: &str, max: usize) -> Vec<String> {
    const B: usize = 38;
    let mut zeilen: Vec<String> = Vec::new();
    for absatz in inhalt.split('\n') {
        let mut z = String::new();
        for wort in absatz.split(' ') {
            let mut wort: Vec<char> = wort.chars().collect();
            if z.chars().count() + wort.len() + 1 > B && !z.is_empty() {
                zeilen.push(std::mem::take(&mut z));
            }
            while wort.len() > B {
                zeilen.push(wort.drain(..B).collect());
            }
            if !z.is_empty() {
                z.push(' ');
            }
            z.extend(wort);
        }
        zeilen.push(z);
    }
    if zeilen.len() > max {
        zeilen.truncate(max);
        let l = zeilen.last_mut().expect("max >= 1");
        while l.chars().count() > B - 2 {
            l.pop();
        }
        l.push_str("..");
    }
    zeilen
}

pub fn meldung() {
    let a = kern::argumente();
    let (titel, inhalt) = a.split_once('\n').unwrap_or((kern::sprache::t("Message", "Meldung"), a.as_str()));
    let (titel, inhalt) = (titel.to_string(), inhalt.to_string());
    let (sw, sh) = bildschirm();
    let zeilen = meldung_zeilen(&inhalt, ((sh - LEISTE_H - 140) / 20).max(1) as usize);
    let (w, h) = (400, 140 + zeilen.len() as i32 * 20);
    let (x, y) = ((sw - w) / 2, ((sh - LEISTE_H - h) / 2).max(0));
    loop {
        match sys::warte_ereignis() {
            1 => {
                sys::neuzeichnen(1);
                sys::fenster((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, 0x33 << 24 | 0xF4F4F4, 0, Some(&titel));
                bild_auf(&symbol(14, 48), 10, 10, |_, _| 0xF4F4F4);
                for (i, z) in zeilen.iter().enumerate() {
                    text(70, 14 + i as i32 * 20, z, 0x202020);
                }
                let by = 14 + zeilen.len() as i32 * 20 + 14;
                sys::knopf(((w - 10 - 110 - 10) as u32) << 16 | 109, (by as u32) << 16 | 39, 2, 0x3A7AC0);
                text(w - 10 - 110 - 10 + 47, by + 12, "OK", 0xFFFFFF);
                sys::neuzeichnen(2);
            }
            3 => {
                let id = sys::knopf_id() >> 8;
                if id == 1 || id == 2 {
                    return;
                }
            }
            _ => {}
        }
    }
}

/// Systemdienste, die nach einem Absturz neu gestartet werden.
pub const DIENSTE: [&str; 3] = ["@icon", "@taskbar", "@tastatur"];

/// Wächter (läuft in der Anzeigeschleife, nicht als Programm – so überlebt
/// er jeden Programmabsturz): meldet Abstürze aller Programme und startet
/// abgestürzte Systemdienste neu.
pub fn waechter() {
    for (name, ende) in kern::neue_abstuerze() {
        let grund = match &ende {
            kern::Ende::Absturz(m) => m.lines().last().unwrap_or("Panik").to_string(),
            kern::Ende::SpeicherVoll => kern::sprache::t("program memory full", "Speicher des Programms voll").to_string(),
            _ => continue,
        };
        // im Log (Extremtest-Auswertung zählt diese Zeilen); bei „Speicher
        // voll“ dahinter, welche Rust-Belegung scheiterte
        let genauer = match &ende {
            kern::Ende::SpeicherVoll => kern::letzte_volle_belegung()
                .map(|(g, f, b)| format!(" (Belegung {g} Byte, frei {} KB, grösster Block {} KB)", f / 1024, b / 1024))
                .unwrap_or_default(),
            _ => String::new(),
        };
        sys::debug_text(&format!("ABSTURZ: Programm {name}: {grund}{genauer}"));
        // „@fotos“ läuft unsichtbar unter der Sperre: nur ins Log (Z79)
        if !matches!(name, "@meldung" | "@fotos") {
            absturz_melden(name, &grund);
        }
        if DIENSTE.contains(&name) {
            let _ = kern::starte_name(name);
        }
    }
}

/// Absturz melden (Rust-Panik/Speicher voll ohne Neustart, oder nach dem
/// Neustart nach einer CPU-Ausnahme).
pub fn absturz_melden(programm: &str, grund: &str) {
    let text = match kern::sprache::aktuell() {
        kern::sprache::Sprache::Englisch => format!("The program \"{programm}\" crashed and was closed.\nReason: {grund}"),
        kern::sprache::Sprache::Deutsch => format!("Das Programm \"{programm}\" ist abgestürzt und wurde beendet.\nGrund: {grund}"),
    };
    melden(kern::sprache::t("Program crashed", "Programm abgestürzt"), &text);
}

// ------------------------------------------------------------ info

#[cfg(not(feature = "guition"))]
const BOARD_NAME: &str = "Waveshare ESP32-P4-WIFI6-Touch-LCD-5";
#[cfg(feature = "guition")]
const BOARD_NAME: &str = "Guition JC4880P443C_I_W";

/// „Läuft seit 2 h 05 min“ aus Sekunden seit dem Start.
pub fn laufzeit_text(s: u64) -> String {
    let (t, h, m) = (s / 86_400, s / 3600 % 24, s / 60 % 60);
    let wert = if t > 0 {
        format!("{t} {} {h} h", kern::sprache::t(if t == 1 { "day" } else { "days" }, if t == 1 { "Tag" } else { "Tage" }))
    } else if h > 0 {
        format!("{h} h {m:02} min")
    } else {
        format!("{m} min")
    };
    format!("{} {wert}", kern::sprache::t("Running for", "Läuft seit"))
}

/// Info-Dialog „Über ESP32-OS“.
pub fn info() {
    let programme = kern::liste().len();
    let zeilen = [
        format!("Version {VERSION}"),
        kern::sprache::t("KolibriOS system functions native,", "KolibriOS-Systemfunktionen nativ,").to_string(),
        kern::sprache::t("without emulator", "ohne Emulator").to_string(),
        BOARD_NAME.to_string(),
        format!("{} {programme}", kern::sprache::t("Running programs:", "Laufende Programme:")),
        kern::sprache::t("KolibriOS parts: GPL-2.0 (LICENSE)", "KolibriOS-Teile: GPL-2.0 (LICENSE)").to_string(),
    ];
    let (w, h) = (440, 280);
    loop {
        match sys::warte_ereignis() {
            1 => {
                sys::neuzeichnen(1);
                sys::fenster(100 << 16 | (w - 1), 20 << 16 | (h - 1), 0x33 << 24 | 0xF4F4F4, 0, Some(&format!("{} {NAME}", kern::sprache::t("About", "Über"))));
                bild_auf(&symbol(49, 64), 10, 10, |_, _| 0xF4F4F4);
                text_gross(90, 18, NAME, 0x1A3A6A, 2);
                for (i, z) in zeilen.iter().enumerate() {
                    text(90, 58 + i as i32 * 20, z, 0x202020);
                }
                // Laufzeit seit dem Start (beim Zeichnen bestimmt)
                text(90, 58 + zeilen.len() as i32 * 20, &laufzeit_text(sys::zeit_ns() / 1_000_000_000), 0x202020);
                sys::knopf(320 << 16 | 99, 182 << 16 | 39, 2, 0x3A7AC0);
                text(320 + 42, 182 + 12, "OK", 0xFFFFFF);
                sys::neuzeichnen(2);
            }
            3 => {
                let id = sys::knopf_id() >> 8;
                if id == 1 || id == 2 {
                    return;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn laufzeit() {
        // Sprache nicht umstellen (gilt für alle Tests im Prozess)
        let v = kern::sprache::t("Running for", "Läuft seit");
        let tag = |en, de| kern::sprache::t(en, de);
        assert_eq!(laufzeit_text(59), format!("{v} 0 min"));
        assert_eq!(laufzeit_text(7_500), format!("{v} 2 h 05 min"));
        assert_eq!(laufzeit_text(86_400 + 3 * 3600), format!("{v} 1 {} 3 h", tag("day", "Tag")));
        assert_eq!(laufzeit_text(3 * 86_400), format!("{v} 3 {} 0 h", tag("days", "Tage")));
        // Z37: über 497 Tage (u32-Hundertstel liefen dort über)
        assert_eq!(laufzeit_text(600 * 86_400 + 7_500), format!("{v} 600 {} 2 h", tag("days", "Tage")));
    }

    #[test]
    fn hauptmenue_hoechstens_15() {
        let a = |programm, auf_desktop| Anwendung { programm, titel: programm, titel_de: programm, symbol: 0, auf_desktop };
        let mut alle: Vec<Anwendung> = ["info", "a", "b", "c", "d", "e", "f", "g", "h", "browser"].into_iter().map(|p| a(p, true)).collect();
        alle.push(a("appstore", false));
        alle.push(a("@spiel_doom", true));
        // 10 Programme + Suchen, Spiele, Mehr, System, Ruhe = 15: alles passt
        let (h, u) = hauptmenue_programme(&alle);
        assert_eq!((h.len(), u.len()), (10, 0));
        // ein elftes Programm wandert nach „Mehr Programme“
        alle.push(a("malen", true));
        let (h, u) = hauptmenue_programme(&alle);
        assert_eq!((h.len(), u.iter().map(|a| a.programm).collect::<Vec<_>>()), (10, vec!["malen"]));
        assert_eq!(h.len() + 5, MENUE_MAX);
    }

    /// Z4–Z8: Der Ordner „Spiele“ passt ebenfalls (höchstens 15 Einträge).
    #[test]
    fn spieleordner_passt() {
        let n = crate::anwendungen().iter().filter(|a| ist_spiel(a.programm)).count();
        assert!((10..=MENUE_MAX).contains(&n), "{n} Spiele");
    }

    use super::*;

    #[test]
    fn meldung_bricht_lange_woerter_und_zeilen() {
        let pfad = "/sd0/1/ESP32-OS/Programme/ein_sehr_langer_ordnername/noch_einer/programm.kex";
        let z = meldung_zeilen(&format!("Absturz in {pfad}"), 8);
        assert!(z.iter().all(|z| z.chars().count() <= 38), "{z:?}");
        assert_eq!(z.concat().replace(' ', ""), format!("Absturzin{pfad}"));
        assert_eq!(meldung_zeilen("kurz und gut", 8), ["kurz und gut"]);
        // Umlaute zählen als ein Zeichen
        let u = "ä".repeat(40);
        assert_eq!(meldung_zeilen(&u, 8), ["ä".repeat(38), "ä".repeat(2)]);
        // zu viele Zeilen: abgeschnitten mit „..“
        let viel = "zeile\n".repeat(20);
        let z = meldung_zeilen(&viel, 5);
        assert_eq!(z.len(), 5);
        assert_eq!(z[4], "zeile..");
    }

    /// O1: Die beim Bauen zerlegten Symbole stimmen mit dem Streifen überein.
    #[test]
    fn symbole_wie_streifen() {
        let s = kolibri::dekoder::dekodieren(include_bytes!("../daten/icons32.png")).expect("PNG").1.pop().expect("Bild");
        assert_eq!(s.h as usize / 32, erzeugt::SYMBOLE_ANZAHL);
        for i in 0..erzeugt::SYMBOLE_ANZAHL {
            let k = symbol_entpacken(&erzeugt::SYMBOLE_32, i, 32);
            assert_eq!(k.px, s.px[i * 1024..(i + 1) * 1024], "Symbol {i} 32×32");
        }
    }
}
