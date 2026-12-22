//! A6 Taskmanager: laufende Programme mit Fäden und Speicher (Heap des
//! Programms), Summen und freier Systemspeicher; „Programm beenden“ erst
//! kooperativ, nach [`WARTE_MS`] zwangsweise – auch Programme, die keine
//! Systemfunktion mehr rufen (Endlosschleife): `kern::zwangsbeenden` hält
//! ihre Tasks an, der Aufräumer gibt Task, Stapel, Heap, Fenster frei.
//!
//! Dazu das Testprogramm `endlostest` (nicht im Menü): Fenster, dann eine
//! Schleife ohne jeden Systemaufruf.

use crate::ui::{self, Art, Schrift};
use kern::sys;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

/// Wartezeit auf das kooperative Ende, danach Zwang.
pub const WARTE_MS: u32 = 2000;

/// Systemspeicher [(frei, gesamt) intern, (frei, gesamt) PSRAM] in Byte.
pub type SpeicherQuelle = fn() -> [(usize, usize); 2];
static SPEICHER: OnceLock<SpeicherQuelle> = OnceLock::new();

/// Quelle des Systemspeichers setzen (Firmware; am PC gibt es keine).
pub fn speicher_quelle_setzen(f: SpeicherQuelle) {
    let _ = SPEICHER.set(f);
}

// Fenster und Aufbau (Arbeitsbereich-Koordinaten)
pub const FX: i32 = 20;
pub const FY: i32 = 4;
pub const FW: i32 = 600;
pub const FH: i32 = 306;
/// Erste Listenzeile, Zeilenhöhe, sichtbare Zeilen.
pub const LISTE_Y: i32 = 22;
pub const ZEILE_H: i32 = 34;
pub const ZEILEN: usize = 5;
/// Knopf „Programm beenden“ (Arbeitsbereich).
pub const BEENDEN: (i32, i32, i32, i32) = (444, 204, 138, 42);
const LISTE_X: i32 = 8;
const LISTE_W: i32 = 530;
/// Spalten: PID, Fäden, Speicherbalken, Speicher als Zahl (rechtsbündig)
const PID_X: i32 = 206;
const FADEN_X: i32 = 258;
const BALKEN: (i32, i32) = (332, 78);
const ZAHL_X: i32 = LISTE_X + LISTE_W - 8;
/// Speicher als Zahl (linker Rand) im Stil „KolibriOS“
const ALT_ZAHL_X: i32 = 350;
const K_BEENDEN: u32 = 2;
const K_HOCH: u32 = 3;
const K_RUNTER: u32 = 4;
/// Zeilenknöpfe tragen die PID (nicht die Zeilennummer): Ändert sich die
/// Liste zwischen Zeichnen und Antippen, wird trotzdem das gezeigte
/// Programm gewählt.
const K_ZEILE: u32 = 0x10_0000;

fn kb(b: usize) -> String {
    b.div_ceil(1024).to_string()
}

fn mb(b: usize) -> String {
    format!("{:.1}", b as f64 / (1024.0 * 1024.0))
}

/// Programme in Anzeigereihenfolge: Anwendungen vor Systemdiensten („@…“),
/// sonst in Startreihenfolge.
pub fn liste() -> Vec<kern::ProzessInfo> {
    let mut v = kern::liste();
    v.sort_by_key(|p| p.name.starts_with('@'));
    v
}

/// Laufender Beenden-Auftrag (Hilfsfaden).
struct Auftrag {
    name: &'static str,
    ergebnis: Arc<AtomicU32>,
}

const LAEUFT: u32 = u32::MAX;

fn zwang_zahl(z: kern::Zwang) -> u32 {
    match z {
        kern::Zwang::Beendet => 0,
        kern::Zwang::Angehalten => 1,
        kern::Zwang::Verwaist => 2,
        kern::Zwang::UnbekanntePid => 3,
    }
}

/// Text und ob alles gut ist.
fn status_text(name: &str, z: u32) -> (String, bool) {
    let t = kern::sprache::t;
    match z {
        LAEUFT => (format!("{} \"{name}\" ...", t("Ending", "Beende")), true),
        0 => (format!("\"{name}\" {}", t("was ended.", "wurde beendet.")), true),
        1 => (format!("\"{name}\" {}", t("hung, force-ended.", "hing, zwangsweise beendet.")), true),
        2 => (format!("\"{name}\" {}", t("could not be stopped.", "liess sich nicht anhalten.")), false),
        _ => (format!("\"{name}\" {}", t("had already ended.", "war schon beendet.")), true),
    }
}

struct Lage {
    /// Ausgewählte PID.
    auswahl: Option<u32>,
    oben: usize,
    status: Option<(String, bool)>,
    auftrag: Option<Auftrag>,
    /// Gezeigter Aufbau (PIDs, Fäden, endet): ändert er sich, wird das
    /// Fenster neu aufgebaut (mit Knöpfen).
    aufbau: Vec<(u32, u32, bool)>,
    /// Gezeigte Zahlen (Speicher je Zeile, Summen): ändern sie sich, werden
    /// nur sie neu gezeichnet – höchstens einmal je Sekunde. Ein ständiger
    /// Neuaufbau nähme die Knöpfe immer wieder kurz weg (Tippen ginge
    /// verloren, Board-Lauf 22.11.).
    werte: Vec<String>,
    werte_zeit: u32,
}

fn aufbau(v: &[kern::ProzessInfo]) -> Vec<(u32, u32, bool)> {
    v.iter().map(|p| (p.pid, p.faeden, p.endet)).collect()
}

fn speicher_text(p: &kern::ProzessInfo) -> String {
    format!("{} / {}", kb(p.heap_belegt), kb(p.heap_groesse))
}

fn summen(v: &[kern::ProzessInfo]) -> [String; 2] {
    let t = kern::sprache::t;
    let belegt: usize = v.iter().map(|p| p.heap_belegt).sum();
    let groesse: usize = v.iter().map(|p| p.heap_groesse).sum();
    let eins = format!("{}: {}   {}: {} / {} MB", t("Programs", "Programme"), v.len(), t("Program memory", "Programmspeicher"), mb(belegt), mb(groesse));
    let zwei = SPEICHER
        .get()
        .map(|q| {
            let [(i_frei, i_ges), (p_frei, p_ges)] = q();
            format!("{}: {} / {} KB   PSRAM {}: {} / {} MB", t("Free RAM", "Frei RAM"), kb(i_frei), kb(i_ges), t("free", "frei"), mb(p_frei), mb(p_ges))
        })
        .unwrap_or_default();
    [eins, zwei]
}

fn werte(l: &Lage, v: &[kern::ProzessInfo]) -> Vec<String> {
    let mut w: Vec<String> = v.iter().skip(l.oben).take(ZEILEN).map(speicher_text).collect();
    w.extend(summen(v));
    w
}

/// Zeile `i`: Name, PID, Fäden, Speicher als Balken und Zahl (der Knopf
/// darüber ist unsichtbar).
fn zeile_zeichnen(l: &Lage, i: usize, p: &kern::ProzessInfo) {
    let f = ui::farben();
    let y = LISTE_Y + i as i32 * ZEILE_H;
    let gewaehlt = l.auswahl == Some(p.pid);
    let dienst = p.name.starts_with('@');
    let farbe = if p.endet { f.text3 } else if dienst { f.text2 } else { f.text };
    let anteil = if p.heap_groesse > 0 { (p.heap_belegt as u64 * 1000 / p.heap_groesse as u64) as i32 } else { 0 };
    let (pid, faeden, speicher) = (p.pid.to_string(), p.faeden.to_string(), speicher_text(p));
    if kern::thema::oldschool() {
        // früher: Zeilen abwechselnd getönt, Speicher nur als Zahl
        sys::malen(|z| {
            let cy = y + ZEILE_H / 2;
            ui::alt_rechteck(z, (LISTE_X, y, LISTE_W, ZEILE_H), if gewaehlt { 0xCFE0F5 } else if i % 2 == 0 { 0xFFFFFF } else { 0xEFEFEF });
            for (x, b, s) in [(LISTE_X + 6, PID_X - LISTE_X - 12, p.name), (PID_X, 50, &pid), (FADEN_X, 50, &faeden), (ALT_ZAHL_X, 180, &speicher)] {
                ui::z_text(z, x, cy, b, Schrift::Text, s, farbe);
            }
        });
        return;
    }
    ui::grund((LISTE_X, y, LISTE_W, ZEILE_H));
    sys::malen(|z| {
        let cy = y + ZEILE_H / 2;
        if gewaehlt {
            ui::z_schleier(z, (LISTE_X, y + 1, LISTE_W, ZEILE_H - 2), 11, (kern::thema::akzent(), if f.dunkel { 84 } else { 36 }));
        } else {
            ui::z_linie(z, f, LISTE_X + 10, y + ZEILE_H - 1, LISTE_W - 20);
        }
        ui::z_text(z, LISTE_X + 12, cy, PID_X - LISTE_X - 20, if gewaehlt { Schrift::TextFett } else { Schrift::Text }, p.name, farbe);
        ui::z_text(z, PID_X, cy, 50, Schrift::Klein, &pid, farbe);
        ui::z_text(z, FADEN_X, cy, 40, Schrift::Klein, &faeden, farbe);
        ui::z_balken(z, f, (BALKEN.0, cy - 3, BALKEN.1, 6), anteil);
        ui::z_rechts(z, ZAHL_X, cy, ZAHL_X - BALKEN.0 - BALKEN.1 - 6, Schrift::Klein, &speicher, farbe);
    });
}

const SUMME_Y: i32 = LISTE_Y + ZEILEN as i32 * ZEILE_H + 6;

fn summen_zeichnen(v: &[kern::ProzessInfo]) {
    let f = ui::farben();
    let [eins, zwei] = summen(v);
    ui::grund((LISTE_X, SUMME_Y, BEENDEN.0 - LISTE_X - 8, 44));
    ui::text(LISTE_X + 12, SUMME_Y + 13, BEENDEN.0 - 40, Schrift::Klein, &eins, f.text2);
    ui::text(LISTE_X + 12, SUMME_Y + 31, BEENDEN.0 - 40, Schrift::Klein, &zwei, f.text2);
}

/// Nur die Zahlen neu (ohne Fensteraufbau, Knöpfe bleiben).
fn werte_zeichnen(l: &mut Lage, v: &[kern::ProzessInfo]) {
    l.werte = werte(l, v);
    l.werte_zeit = sys::zeitzaehler();
    for (i, p) in v.iter().skip(l.oben).take(ZEILEN).enumerate() {
        zeile_zeichnen(l, i, p);
    }
    summen_zeichnen(v);
}

/// Ganzes Fenster mit Knöpfen.
fn zeichnen(l: &mut Lage, v: &[kern::ProzessInfo]) {
    let t = kern::sprache::t;
    l.oben = l.oben.min(v.len().saturating_sub(ZEILEN));
    l.aufbau = aufbau(v);
    l.werte = werte(l, v);
    l.werte_zeit = sys::zeitzaehler();
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | ui::fenstergrund(0xF4F4F4), 0, Some(t("Task manager", "Task-Manager")));
    ui::seite();
    let f = ui::farben();
    sys::malen(|z| {
        for (x, s) in [(LISTE_X + 12, t("Program", "Programm")), (PID_X, "PID"), (FADEN_X, t("Threads", "Fäden")), (if kern::thema::oldschool() { ALT_ZAHL_X } else { BALKEN.0 }, t("Memory (KB)", "Speicher (KB)"))] {
            ui::z_text(z, x, 10, 180, Schrift::KleinFett, s, f.text2);
        }
    });
    for (i, p) in v.iter().skip(l.oben).take(ZEILEN).enumerate() {
        ui::ziel(K_ZEILE | p.pid, (LISTE_X, LISTE_Y + i as i32 * ZEILE_H, LISTE_W, ZEILE_H));
        zeile_zeichnen(l, i, p);
    }
    if v.len() > ZEILEN {
        let x = LISTE_X + LISTE_W + 6;
        let h = ZEILEN as i32 * ZEILE_H / 2 - 4;
        ui::knopf_mit(K_HOCH, (x, LISTE_Y, 40, h), if l.oben > 0 { Art::Normal } else { Art::Aus }, Some(ui::Zeichen::Hoch), "");
        ui::knopf_mit(K_RUNTER, (x, LISTE_Y + h + 8, 40, h), if l.oben + ZEILEN < v.len() { Art::Normal } else { Art::Aus }, Some(ui::Zeichen::Runter), "");
    }
    summen_zeichnen(v);
    let aktiv = l.auswahl.is_some() && l.auftrag.is_none();
    let s = t("End program", "Beenden");
    sys::malen(|z| ui::z_knopf(z, f, BEENDEN, if aktiv { Art::Gefahr } else { Art::Aus }, None, s));
    // auch ohne Auswahl antippbar (sagt, was fehlt)
    ui::ziel(K_BEENDEN, BEENDEN);
    if let Some((s, gut)) = &l.status {
        let b = (LISTE_X, SUMME_Y + 4, BEENDEN.0 - LISTE_X - 10, 36);
        ui::grund(b);
        ui::meldung(b, s, *gut);
    }
    sys::neuzeichnen(2);
}

/// Programm „taskmanager“.
pub fn programm() {
    let eigen = kern::eigene_pid();
    let mut l = Lage { auswahl: None, oben: 0, status: None, auftrag: None, aufbau: Vec::new(), werte: Vec::new(), werte_zeit: 0 };
    loop {
        // Zeitüberschreitung 1 s: Liste auffrischen
        let ereignis = sys::warte_ereignis_max(100);
        let mut neu = false;
        match ereignis {
            1 => neu = true,
            3 => {
                let id = sys::knopf_id() >> 8;
                let v = liste();
                match id {
                    1 => return,
                    K_HOCH => {
                        l.oben = l.oben.saturating_sub(ZEILEN - 1);
                        neu = true;
                    }
                    K_RUNTER => {
                        l.oben = (l.oben + ZEILEN - 1).min(v.len().saturating_sub(ZEILEN));
                        neu = true;
                    }
                    K_BEENDEN if l.auftrag.is_none() => {
                        neu = true;
                        match l.auswahl.and_then(|pid| v.iter().find(|p| p.pid == pid)) {
                            None => l.status = Some((kern::sprache::t("Tap a program first.", "Erst ein Programm antippen.").into(), false)),
                            Some(p) if Some(p.pid) == eigen => return,
                            Some(p) if p.name.starts_with('@') => {
                                l.status = Some((kern::sprache::t("System services cannot be ended.", "Systemdienste lassen sich nicht beenden.").into(), false));
                            }
                            Some(p) => {
                                let pid = p.pid;
                                let ergebnis = Arc::new(AtomicU32::new(LAEUFT));
                                let e2 = ergebnis.clone();
                                sys::debug_text(&format!("Taskmanager: beende \"{}\" (PID {pid})", p.name));
                                let r = sys::faden(16, Box::new(move || e2.store(zwang_zahl(kern::zwangsbeenden(pid, WARTE_MS)), Ordering::Release)));
                                if r < 0 {
                                    ergebnis.store(zwang_zahl(kern::zwangsbeenden(pid, WARTE_MS)), Ordering::Release);
                                }
                                l.status = Some(status_text(p.name, LAEUFT));
                                l.auftrag = Some(Auftrag { name: p.name, ergebnis });
                            }
                        }
                    }
                    _ if id & K_ZEILE != 0 => {
                        let pid = id & !K_ZEILE;
                        if v.iter().any(|p| p.pid == pid) {
                            l.auswahl = Some(pid);
                            // eine Meldung zur vorigen Auswahl gilt nicht mehr
                            l.status = None;
                            neu = true;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if let Some(a) = &l.auftrag {
            let z = a.ergebnis.load(Ordering::Acquire);
            if z != LAEUFT {
                sys::debug_text(&format!("Taskmanager: \"{}\" Ergebnis {z}", a.name));
                l.status = Some(status_text(a.name, z));
                l.auftrag = None;
                l.auswahl = None;
                neu = true;
            }
        }
        let v = liste();
        if neu || aufbau(&v) != l.aufbau {
            zeichnen(&mut l, &v);
        } else if sys::zeitzaehler().wrapping_sub(l.werte_zeit) >= 100 && werte(&l, &v) != l.werte {
            werte_zeichnen(&mut l, &v);
        }
    }
}

/// Nur für Tests am PC: lässt die Endlosschleife enden (am PC lassen sich
/// Threads nicht von aussen anhalten). Kein Systemaufruf – am Board nie gesetzt.
pub static ENDLOS_STOPP: AtomicBool = AtomicBool::new(false);

/// Testprogramm „endlostest“: Fenster, dann Endlosschleife ohne
/// Systemaufruf, die ständig im eigenen Heap belegt und freigibt (prüft,
/// dass nie mit gesetzter Heap-Sperre angehalten wird).
pub fn endlostest() {
    sys::pruefe_ereignis();
    sys::neuzeichnen(1);
    sys::fenster(150 << 16 | 299, 120 << 16 | 119, 0x33 << 24 | ui::fenstergrund(0xF4F4F4), 0, Some(kern::sprache::t("Endless loop", "Endlosschleife")));
    ui::text(14, 20, 270, Schrift::Text, kern::sprache::t("Hangs on purpose (no system calls).", "Hängt absichtlich (keine Systemaufrufe)."), ui::farben().text);
    sys::neuzeichnen(2);
    sys::debug_text("endlostest: Schleife ohne Systemaufruf beginnt");
    let mut n = 0u32;
    let mut v: Vec<u32> = Vec::new();
    while !ENDLOS_STOPP.load(Ordering::Relaxed) {
        n = core::hint::black_box(n.wrapping_add(1));
        v.push(n);
        if v.len() >= 256 {
            v = core::hint::black_box(Vec::new());
        }
    }
}
