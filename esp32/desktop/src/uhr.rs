//! A3: Uhr mit Wecker und Timer (Auftrag Abschnitt 5).
//!
//! Vier Reiter: „Uhr“ (Uhrzeit gross, Datum, Schalter für den Wecker),
//! „Wecker“ (Stunde/Minute mit Pfeilen, an/aus – gespeichert in den
//! Einstellungen), „Timer“ (Minuten/Sekunden, Start/Pause, Zurücksetzen) und
//! „Stoppuhr“ (Zehntelsekunden, Runden; Z6 18.12.). Läuft der Timer ab oder
//! ist die Weckzeit erreicht, klingelt die Uhr: „Stoppen“, beim Wecker auch
//! „Schlummern“, Signalton jede Sekunde (höchstens eine Minute lang).
//!
//! Den Wecker prüft die Taskleiste zweimal je Sekunde ([`wecker_pruefen`]):
//! Er klingelt auch, wenn die Uhr nicht offen ist – sie wird dann gestartet.

use crate::konfig;
use crate::ui::{self, Art, Lage, Schrift, Zeichen};
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};
use kern::sys;

// Fenster (Arbeitsbereich-Koordinaten)
pub const FX: i32 = 120;
pub const FY: i32 = 4;
pub const FW: i32 = 400;
pub const FH: i32 = 306;
/// Breite des Inhalts (Fenster ohne Rand)
const IW: i32 = FW - 10;

/// Knöpfe
pub const K_REITER: u32 = 2; // 2, 3, 4, 5
pub const K_STOPP: u32 = 10;
pub const K_STUNDE_PLUS: u32 = 11;
pub const K_STUNDE_MINUS: u32 = 12;
pub const K_MINUTE_PLUS: u32 = 13;
pub const K_MINUTE_MINUS: u32 = 14;
pub const K_WECKER_AN: u32 = 15;
pub const K_T_MIN_PLUS: u32 = 20;
pub const K_T_MIN_MINUS: u32 = 21;
pub const K_T_SEK_PLUS: u32 = 22;
pub const K_T_SEK_MINUS: u32 = 23;
pub const K_T_START: u32 = 24;
pub const K_T_ZURUECK: u32 = 25;
pub const K_S_START: u32 = 30;
pub const K_S_RUNDE: u32 = 31;
pub const K_SCHLUMMERN: u32 = 32;

/// Reiter oben
const REITER: Lage = (8, 0, IW - 16, 40);
/// Grosse Ziffern: Mitte der Zeile auf den Seiten „Uhr“ und „Stoppuhr“
const GROSS_CY: i32 = 92;
/// Stellen (Wecker, Timer): Mitte der beiden Spalten und Breite einer Spalte
const SPALTE: [i32; 2] = [IW / 2 - 58, IW / 2 + 58];
const SPALTE_W: i32 = 96;
const STELL_CY: i32 = 126;
/// Untere Knopfreihe
const UNTEN_Y: i32 = 204;

/// Was klingelt: 0 nichts, 1 Wecker, 2 Timer.
pub static KLINGELN: AtomicU8 = AtomicU8::new(0);
/// Minute (lokal, seit 1970), in der der Wecker zuletzt geklingelt hat –
/// oder in der er gestellt wurde (die laufende Minute klingelt dann nicht).
/// Beim Zurückstellen der Uhr im Herbst wiederholt sich die lokale Minute,
/// der Wecker klingelt also auch dann nur einmal.
static WECKER_MINUTE: AtomicU32 = AtomicU32::new(0);
/// Schlummern: lokale Minute (seit 1970), in der der Wecker wieder klingelt;
/// 0 = nicht.
pub static SCHLUMMER: AtomicU32 = AtomicU32::new(0);
/// Timer für die Glas-Insel (Z85): Rest und Dauer in Sekunden, läuft.
static TIMER_REST: AtomicU32 = AtomicU32::new(0);
static TIMER_SOLL: AtomicU32 = AtomicU32::new(0);
static TIMER_LAEUFT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Timer, der läuft oder angehalten ist: (Rest, Dauer in Sekunden, läuft).
pub fn timer_stand() -> Option<(u32, u32, bool)> {
    let (rest, soll, laeuft) = (TIMER_REST.load(Relaxed), TIMER_SOLL.load(Relaxed), TIMER_LAEUFT.load(Relaxed));
    (laeuft || rest > 0 && rest < soll).then_some((rest, soll, laeuft))
}

/// So viele Minuten schlummert der Wecker.
pub const SCHLUMMER_MIN: u32 = 10;

/// Klingelnden Wecker verschieben (Knopf „Schlummern“ in der Uhr und auf dem
/// Sperrbild). false, wenn gerade kein Wecker klingelt (ein Timer endet).
pub fn schlummern() -> bool {
    let Some(l) = lokal_jetzt() else { return false };
    if KLINGELN.compare_exchange(1, 0, Relaxed, Relaxed).is_err() {
        return false;
    }
    SCHLUMMER.store(l.div_euclid(60) as u32 + SCHLUMMER_MIN, Relaxed);
    true
}

/// Ist das Schlummern in Minute `jetzt` vorbei? (klingeln, erledigt) – war
/// das Gerät zur rechten Zeit aus, klingelt es bis 30 Minuten danach noch.
fn schlummer_faellig(bis: u32, jetzt: u32) -> (bool, bool) {
    if bis == 0 || jetzt < bis {
        // Uhr weit zurückgestellt: nicht tagelang warten
        return (false, bis != 0 && bis - jetzt > 60);
    }
    (jetzt - bis <= 30, true)
}

/// Zuletzt gezeichneter Haupttext (für Tests und das Board-Log).
static ZULETZT: crate::Textmerker = crate::Textmerker::neu();

/// Text, den die Uhr zuletzt gross angezeigt hat.
pub fn anzeige_zuletzt() -> String {
    ZULETZT.holen()
}

fn anzeige_merken(s: &str) {
    ZULETZT.setzen(s);
}

/// Lage eines Knopfs (x, y, Breite, Höhe; Arbeitsbereich des Fensters).
pub fn knopf_lage(k: u32) -> Lage {
    let spalte = |i: usize, y: i32| (SPALTE[i] - SPALTE_W / 2, y, SPALTE_W, 42);
    let paar = |i: i32, y: i32| (IW / 2 - 178 + i * 182, y, 174, 46);
    match k {
        2..=5 => {
            let (x, y, w, h) = REITER;
            let i = (k - K_REITER) as i32;
            (x + w * i / 4, y, w / 4, h)
        }
        K_STOPP => paar(0, 160),
        K_SCHLUMMERN => paar(1, 160),
        K_STUNDE_PLUS | K_T_MIN_PLUS => spalte(0, 50),
        K_STUNDE_MINUS | K_T_MIN_MINUS => spalte(0, 158),
        K_MINUTE_PLUS | K_T_SEK_PLUS => spalte(1, 50),
        K_MINUTE_MINUS | K_T_SEK_MINUS => spalte(1, 158),
        K_WECKER_AN => (24, UNTEN_Y, IW - 48, 46),
        K_T_START => paar(0, UNTEN_Y),
        K_T_ZURUECK => paar(1, UNTEN_Y),
        K_S_START => paar(0, 132),
        K_S_RUNDE => paar(1, 132),
        _ => (0, 0, 0, 0),
    }
}

/// Mitte eines Knopfs (Arbeitsbereich) – für Tests und den Autopiloten.
pub fn knopf_mitte(k: u32) -> (i32, i32) {
    let (x, y, w, h) = knopf_lage(k);
    (x + w / 2, y + h / 2)
}

/// Lokale Zeit in Sekunden seit 1970 (None: Uhr nicht gestellt).
fn lokal_jetzt() -> Option<i64> {
    let t = kern::zeit::unix();
    (t >= konfig::UHR_GUELTIG_AB).then(|| kern::zeit::lokal(t))
}

/// Wecker prüfen (Taskleiste, alle 0,5 s): Weckzeit erreicht → klingeln,
/// die Uhr starten, wenn sie nicht läuft.
pub fn wecker_pruefen() {
    // Klingeln ohne laufende Uhr (Start fehlgeschlagen, zwangsweise beendet):
    // nach 3 s zurücksetzen – sonst bliebe der Bildschirm für immer an
    // (`wach_halten`) und die nächste Uhr klingelte ohne Anlass
    static VERWAIST: AtomicU32 = AtomicU32::new(0);
    if KLINGELN.load(Relaxed) != 0 && !uhr_laeuft() {
        if VERWAIST.fetch_add(1, Relaxed) >= 6 {
            KLINGELN.store(0, Relaxed);
            VERWAIST.store(0, Relaxed);
            sys::debug_text("Uhr: Klingeln ohne laufende Uhr beendet");
        }
    } else {
        VERWAIST.store(0, Relaxed);
    }
    let Some(l) = lokal_jetzt() else { return };
    let (jetzt_klingeln, erledigt) = schlummer_faellig(SCHLUMMER.load(Relaxed), l.div_euclid(60) as u32);
    if erledigt {
        SCHLUMMER.store(0, Relaxed);
    }
    if jetzt_klingeln {
        sys::debug_text("Uhr: Schlummern vorbei");
        if !klingeln() {
            // Start gescheitert: gleich noch einmal
            SCHLUMMER.store(l.div_euclid(60) as u32, Relaxed);
        }
        return;
    }
    let w = konfig::WECKER.load(Relaxed);
    if w & 1 << 16 == 0 {
        return;
    }
    if (l.rem_euclid(86_400) / 60) as u32 != w & 0xFFFF {
        return;
    }
    let minute = l.div_euclid(60) as u32;
    if WECKER_MINUTE.swap(minute, Relaxed) == minute {
        return;
    }
    // ein neuer Wecker ersetzt das Schlummern des vorigen
    SCHLUMMER.store(0, Relaxed);
    sys::debug_text(&format!("Uhr: Wecker {:02}:{:02} klingelt", (w & 0xFFFF) / 60, (w & 0xFFFF) % 60));
    if !klingeln() {
        // Speicher gerade knapp? In derselben Minute weiter versuchen,
        // statt den Wecker still ausfallen zu lassen
        WECKER_MINUTE.store(u32::MAX, Relaxed);
    }
}

/// Wecker klingeln lassen und die Uhr starten, wenn sie nicht läuft.
fn klingeln() -> bool {
    KLINGELN.store(1, Relaxed);
    if uhr_laeuft() {
        return true;
    }
    let r = kern::datei::starten("/sys/uhr", "");
    if r < 0 {
        KLINGELN.store(0, Relaxed);
        sys::debug_text(&format!("Uhr: Start für den Wecker fehlgeschlagen ({}), neuer Versuch", -r));
    }
    r >= 0
}

/// Läuft die Uhr (und endet nicht gerade)?
fn uhr_laeuft() -> bool {
    kern::liste().iter().any(|p| p.name == "uhr" && !p.endet)
}

fn knopf(k: u32, art: Art, text: &str) {
    ui::knopf(k, knopf_lage(k), art, text);
}

/// Pfeil zum Stellen (keine eigene Fläche: die Ziffern dazwischen gehören dazu).
fn pfeil(k: u32, was: Zeichen) {
    let l = knopf_lage(k);
    let f = ui::farben();
    sys::malen(|z| {
        if kern::thema::oldschool() {
            // früher: helle blaue Tasten mit + und −
            ui::alt_knopf(z, l, 0xC9D6EA);
            ui::z_mitte(z, l.0, l.1 + l.3 / 2, l.2, Schrift::Riesig, if was == Zeichen::Hoch { "+" } else { "-" }, f.text);
            return;
        }
        ui::z_schleier(z, l, 14, f.fuellung);
        ui::z_zeichen(z, l.0 + l.2 / 2, l.1 + l.3 / 2, 24, was, f.text);
    });
    ui::ziel(k, l);
}

const WOCHENTAGE: [(&str, &str); 7] = [
    ("Sunday", "Sonntag"),
    ("Monday", "Montag"),
    ("Tuesday", "Dienstag"),
    ("Wednesday", "Mittwoch"),
    ("Thursday", "Donnerstag"),
    ("Friday", "Freitag"),
    ("Saturday", "Samstag"),
];

/// Timer: eingestellte Dauer, Rest, Ende (läuft).
#[derive(Default)]
struct Timer {
    soll_s: u32,
    /// Rest in ms, solange er nicht läuft
    rest_ms: u64,
    /// Ende (zeit_ns), wenn er läuft
    ende_ns: Option<u64>,
}

impl Timer {
    fn rest_ms(&self, jetzt_ns: u64) -> u64 {
        match self.ende_ns {
            Some(e) => e.saturating_sub(jetzt_ns) / 1_000_000,
            None => self.rest_ms,
        }
    }

    /// Anzeige „MM:SS“ (Sekunden aufgerundet).
    fn text(&self, jetzt_ns: u64) -> String {
        let s = self.rest_ms(jetzt_ns).div_ceil(1000);
        format!("{:02}:{:02}", s / 60, s % 60)
    }

    fn stellen(&mut self, delta_s: i32) {
        if self.ende_ns.is_some() {
            return;
        }
        let alt = self.soll_s;
        self.soll_s = (self.soll_s as i32 + delta_s).clamp(0, 99 * 60 + 59) as u32;
        let voll = u64::from(alt) * 1000;
        // angehalten (Rest unter der Dauer): der Rest ändert sich um dasselbe
        // (03:20 von 05:00, +1 min → 04:20 statt neu 06:00); fällt er auf 0,
        // beginnt er neu mit der ganzen Dauer
        let rest = if self.rest_ms < voll {
            (self.rest_ms as i64 + (i64::from(self.soll_s) - i64::from(alt)) * 1000).max(0) as u64
        } else {
            0
        };
        self.rest_ms = if rest > 0 { rest } else { u64::from(self.soll_s) * 1000 };
    }
}

/// Stoppuhr: Zeit bis zum letzten Anhalten, Start (läuft), Runden
/// (Gesamtzeit beim Drücken von „Runde“).
#[derive(Default)]
struct Stoppuhr {
    bisher_ns: u64,
    seit_ns: Option<u64>,
    runden: Vec<u64>,
}

impl Stoppuhr {
    fn stand_ns(&self, jetzt_ns: u64) -> u64 {
        self.bisher_ns + self.seit_ns.map_or(0, |s| jetzt_ns.saturating_sub(s))
    }

    fn start_stopp(&mut self, jetzt_ns: u64) {
        match self.seit_ns.take() {
            Some(s) => self.bisher_ns += jetzt_ns.saturating_sub(s),
            None => self.seit_ns = Some(jetzt_ns),
        }
    }

    /// Läuft sie: Runde merken (höchstens `RUNDEN_MAX`); steht sie: auf null.
    fn runde_zurueck(&mut self, jetzt_ns: u64) {
        if self.seit_ns.is_some() {
            if self.runden.len() < RUNDEN_MAX {
                self.runden.push(self.stand_ns(jetzt_ns));
            }
        } else {
            *self = Stoppuhr::default();
        }
    }
}

/// Höchstens 99 Runden: „99. MM:SS.z“ (11 Zeichen) passt in eine Spalte
/// der Rundenliste (96 px), eine dreistellige Nummer nicht mehr.
const RUNDEN_MAX: usize = 99;

/// „MM:SS.z“ (Zehntel abgeschnitten).
fn stoppuhr_text(ns: u64) -> String {
    let z = ns / 100_000_000;
    format!("{:02}:{:02}.{}", z / 600, z / 10 % 60, z % 10)
}

struct Zustand {
    reiter: u32,
    timer: Timer,
    stoppuhr: Stoppuhr,
    /// Klingeln: seit (zeit_ns) und letzter Ton
    klingeln_seit: Option<u64>,
    letzter_ton: u64,
    /// zuletzt gezeichnete Zeitanzeige (nur bei Änderung neu zeichnen)
    gezeichnet: String,
}

fn wecker() -> (u32, bool) {
    let w = konfig::WECKER.load(Relaxed);
    (w & 0xFFFF, w & 1 << 16 != 0)
}

/// Grosse Anzeige des aktuellen Reiters.
fn anzeige_text(z: &Zustand, jetzt_ns: u64) -> String {
    if z.klingeln_seit.is_some() {
        return match KLINGELN.load(Relaxed) {
            1 => {
                let (m, _) = wecker();
                format!("{} {:02}:{:02}", kern::sprache::t("Alarm", "Wecker"), m / 60, m % 60)
            }
            _ => kern::sprache::t("Timer done", "Timer abgelaufen").to_string(),
        };
    }
    match z.reiter {
        0 => match lokal_jetzt() {
            Some(l) => {
                let s = l.rem_euclid(86_400);
                format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            }
            None => "--:--:--".into(),
        },
        1 => {
            let (m, _) = wecker();
            format!("{:02}:{:02}", m / 60, m % 60)
        }
        2 => z.timer.text(jetzt_ns),
        _ => stoppuhr_text(z.stoppuhr.stand_ns(jetzt_ns)),
    }
}

fn zeichnen(z: &mut Zustand) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | ui::fenstergrund(0xE8EAEE), 0, Some(kern::sprache::t("Clock", "Uhr")));
    ui::seite();
    z.gezeichnet.clear();
    if z.klingeln_seit.is_some() {
        klingeln_zeichnen(z);
        sys::neuzeichnen(2);
        return;
    }
    let namen = [kern::sprache::t("Clock", "Uhr"), kern::sprache::t("Alarm", "Wecker"), "Timer", kern::sprache::t("Stopwatch", "Stoppuhr")];
    ui::reiter(K_REITER, REITER, &namen, z.reiter as usize);
    match z.reiter {
        0 => {
            let (m, an) = wecker();
            ui::schalter_zeile(K_WECKER_AN, knopf_lage(K_WECKER_AN), &format!("{} {:02}:{:02}", kern::sprache::t("Alarm", "Wecker"), m / 60, m % 60), an, false);
        }
        1 => {
            for (k, was) in [(K_STUNDE_PLUS, Zeichen::Hoch), (K_MINUTE_PLUS, Zeichen::Hoch), (K_STUNDE_MINUS, Zeichen::Runter), (K_MINUTE_MINUS, Zeichen::Runter)] {
                pfeil(k, was);
            }
            let (_, an) = wecker();
            ui::schalter_zeile(K_WECKER_AN, knopf_lage(K_WECKER_AN), if kern::thema::oldschool() { kern::sprache::t("Alarm", "Wecker") } else { kern::sprache::t("Alarm on", "Wecker eingeschaltet") }, an, false);
        }
        3 => {
            let u = &z.stoppuhr;
            let (a, b) = match (u.seit_ns.is_some(), u.bisher_ns > 0) {
                (true, _) => (kern::sprache::t("Stop", "Stopp"), kern::sprache::t("Lap", "Runde")),
                (false, true) => (kern::sprache::t("Resume", "Weiter"), kern::sprache::t("Reset", "Zurücksetzen")),
                (false, false) => ("Start", kern::sprache::t("Reset", "Zurücksetzen")),
            };
            knopf(K_S_START, if u.seit_ns.is_some() { Art::Gefahr } else { Art::Haupt }, a);
            knopf(K_S_RUNDE, if u.seit_ns.is_some() || u.bisher_ns > 0 { Art::Normal } else { Art::Aus }, b);
            runden_zeichnen(u);
        }
        _ => {
            for (k, was) in [(K_T_MIN_PLUS, Zeichen::Hoch), (K_T_SEK_PLUS, Zeichen::Hoch), (K_T_MIN_MINUS, Zeichen::Runter), (K_T_SEK_MINUS, Zeichen::Runter)] {
                pfeil(k, was);
            }
            knopf(K_T_START, Art::Haupt, if z.timer.ende_ns.is_some() { "Pause" } else { "Start" });
            knopf(K_T_ZURUECK, Art::Normal, kern::sprache::t("Reset", "Zurücksetzen"));
        }
    }
    anzeige_zeichnen(z, sys::zeit_ns());
    sys::neuzeichnen(2);
}

/// Letzte sechs Runden (neueste zuerst): Nummer und Rundenzeit, die
/// schnellste grün.
fn runden_zeichnen(u: &Stoppuhr) {
    let f = ui::farben();
    let zeit = |i: usize| u.runden[i] - if i == 0 { 0 } else { u.runden[i - 1] };
    let beste = (0..u.runden.len()).filter(|_| u.runden.len() > 1).min_by_key(|&i| zeit(i));
    let texte: Vec<(usize, String)> = (0..u.runden.len()).rev().take(6).map(|i| (i, stoppuhr_text(zeit(i)))).collect();
    sys::malen(|z| {
        for (platz, (i, s)) in texte.iter().enumerate() {
            let (x, y) = (26 + platz as i32 % 3 * 118, 202 + platz as i32 / 3 * 26);
            let farbe = if Some(*i) == beste { f.gruen } else { f.text };
            ui::z_text(z, x, y, 30, Schrift::Klein, &(i + 1).to_string(), f.text2);
            ui::z_text(z, x + 24, y, 90, Schrift::Text, s, farbe);
        }
    });
}

/// Nur die Zeitanzeige neu (jede Sekunde bzw. nach dem Stellen).
fn anzeige_zeichnen(z: &mut Zustand, jetzt_ns: u64) {
    let s = anzeige_text(z, jetzt_ns);
    if s == z.gezeichnet || z.klingeln_seit.is_some() {
        return;
    }
    anzeige_merken(&s);
    z.gezeichnet = s.clone();
    let f = ui::farben();
    sys::neuzeichnen(3);
    match z.reiter {
        0 => {
            // Stunde und Minute gross, Sekunden klein daneben; Datum
            let datum = lokal_jetzt().map(|l| {
                let tage = l.div_euclid(86_400);
                let (j, m, d) = kern::zeit::datum_aus_tagen(tage);
                let (en, de) = WOCHENTAGE[kern::zeit::wochentag(tage) as usize % 7];
                format!("{}, {d:02}.{m:02}.{j}", kern::sprache::t(en, de))
            });
            ui::grund((0, 44, IW, 150));
            if kern::thema::oldschool() {
                use crate::alt::{breit, text_mal};
                text_mal((IW - 4 * breit(&s)) / 2, 62, &s, 0x101010, 4);
                let d = datum.as_deref().unwrap_or(kern::sprache::t("Clock not set", "Uhr nicht gestellt"));
                text_mal((IW - 2 * breit(d)) / 2, 144, d, 0x303030, 2);
                sys::neuzeichnen(2);
                return;
            }
            sys::malen(|m| {
                let (gross, sek) = s.split_at(5);
                let sek = sek.trim_start_matches(':');
                let b = kern::glatt::breite(Schrift::UhrGross, gross);
                let x = (IW - b - 44) / 2;
                ui::z_text(m, x, GROSS_CY + 8, IW, Schrift::UhrGross, gross, f.text);
                // Sekunden auf der Grundlinie der grossen Ziffern
                let unten = GROSS_CY + 8 + kern::glatt::versal(Schrift::UhrGross) / 2 - kern::glatt::versal(Schrift::Gross) / 2;
                ui::z_text(m, x + b + 8, unten, 60, Schrift::Gross, sek, f.text2);
                let d = datum.as_deref().unwrap_or(kern::sprache::t("Clock not set", "Uhr nicht gestellt"));
                ui::z_mitte(m, 0, 164, IW, Schrift::Text, d, f.text2);
            });
        }
        3 => {
            ui::grund((0, 50, IW, 78));
            if kern::thema::oldschool() {
                crate::alt::text_mal((IW - 4 * crate::alt::breit(&s)) / 2, GROSS_CY - 34, &s, 0x101010, 4);
            } else {
                sys::malen(|m| ui::z_mitte(m, 0, GROSS_CY - 2, IW, Schrift::Uhr, &s, f.text));
            }
        }
        _ => {
            // „HH:MM“ bzw. „MM:SS“ zwischen den Pfeilen
            ui::grund((SPALTE[0] - SPALTE_W / 2, 94, SPALTE[1] - SPALTE[0] + SPALTE_W, 62));
            sys::malen(|m| {
                let (a, b) = s.split_once(':').unwrap_or((&s, ""));
                for (cx, w) in SPALTE.iter().zip([a, b]) {
                    ui::z_mitte(m, cx - SPALTE_W / 2, STELL_CY, SPALTE_W, Schrift::Uhr, w, f.text);
                }
                ui::z_mitte(m, IW / 2 - 20, STELL_CY - 4, 40, Schrift::Uhr, ":", f.text2);
            });
        }
    }
    sys::neuzeichnen(2);
}

fn klingeln_zeichnen(z: &Zustand) {
    let f = ui::farben();
    let s = anzeige_text(z, 0);
    anzeige_merken(&s);
    let wecker_klingelt = KLINGELN.load(Relaxed) == 1;
    sys::malen(|m| {
        ui::z_schleier(m, (IW / 2 - 30, 14, 60, 60), 30, (kern::thema::akzent(), if f.dunkel { 90 } else { 40 }));
        ui::z_zeichen(m, IW / 2, 44, 24, if wecker_klingelt { Zeichen::Glocke } else { Zeichen::Uhr }, kern::thema::akzent_text());
        ui::z_mitte(m, 0, 112, IW, Schrift::Riesig, &s, f.text);
    });
    if wecker_klingelt {
        knopf(K_STOPP, Art::Gefahr, kern::sprache::t("Stop", "Stoppen"));
        knopf(K_SCHLUMMERN, Art::Normal, &format!("{} {SCHLUMMER_MIN} min", kern::sprache::t("Snooze", "Schlummern")));
    } else {
        // Timer: nur stoppen, der Knopf über beide Plätze
        let (a, b) = (knopf_lage(K_STOPP), knopf_lage(K_SCHLUMMERN));
        ui::knopf(K_STOPP, (a.0, a.1, b.0 + b.2 - a.0, a.3), Art::Gefahr, kern::sprache::t("Stop", "Stoppen"));
    }
}

/// Eigenes Fenster nach vorn (Wecker klingelt, Fenster liegt hinten).
fn nach_vorn() {
    let pid = kern::eigene_pid();
    if let Some(f) = sys::fenster_liste().iter().find(|f| Some(f.pid) == pid) {
        sys::system(3, f.slot as u32);
    }
}

/// Programm „uhr“.
pub fn programm() {
    let mut z = Zustand { reiter: 0, timer: Timer::default(), stoppuhr: Stoppuhr::default(), klingeln_seit: None, letzter_ton: 0, gezeichnet: String::new() };
    z.timer.stellen(5 * 60);
    loop {
        let e = sys::warte_ereignis_max(10);
        let jetzt = sys::zeit_ns();
        match e {
            1 => zeichnen(&mut z),
            3 => {
                let id = sys::knopf_id() >> 8;
                match id {
                    1 => {
                        // Schliessen beendet auch das Klingeln
                        KLINGELN.store(0, Relaxed);
                        return;
                    }
                    2..=5 => {
                        z.reiter = id - K_REITER;
                        zeichnen(&mut z);
                    }
                    K_STOPP => {
                        sys::debug_text("Uhr: Stopp");
                        KLINGELN.store(0, Relaxed);
                        z.klingeln_seit = None;
                        zeichnen(&mut z);
                    }
                    K_SCHLUMMERN => {
                        let ok = schlummern();
                        sys::debug_text(&format!("Uhr: Schlummern ({ok})"));
                        if !ok {
                            KLINGELN.store(0, Relaxed);
                        }
                        z.klingeln_seit = None;
                        zeichnen(&mut z);
                    }
                    K_STUNDE_PLUS | K_STUNDE_MINUS | K_MINUTE_PLUS | K_MINUTE_MINUS | K_WECKER_AN => {
                        let (m, an) = wecker();
                        let (m, an) = match id {
                            K_STUNDE_PLUS => (m + 60, an),
                            K_STUNDE_MINUS => (m + 23 * 60, an),
                            K_MINUTE_PLUS => (m / 60 * 60 + (m % 60 + 1) % 60, an),
                            K_MINUTE_MINUS => (m / 60 * 60 + (m % 60 + 59) % 60, an),
                            _ => (m, !an),
                        };
                        if !konfig::wecker_setzen(m, an) {
                            sys::debug_text("Uhr: Wecker nicht gespeichert");
                        }
                        // beim Durchstellen über die aktuelle Uhrzeit nicht
                        // sofort klingeln
                        if let Some(l) = lokal_jetzt() {
                            WECKER_MINUTE.store(l.div_euclid(60) as u32, Relaxed);
                        }
                        let (m, an) = wecker();
                        sys::debug_text(&format!("Uhr: Wecker {:02}:{:02} {}", m / 60, m % 60, if an { "an" } else { "aus" }));
                        if id == K_WECKER_AN {
                            zeichnen(&mut z);
                        } else {
                            anzeige_zeichnen(&mut z, jetzt);
                        }
                    }
                    K_T_MIN_PLUS | K_T_MIN_MINUS | K_T_SEK_PLUS | K_T_SEK_MINUS => {
                        z.timer.stellen(match id {
                            K_T_MIN_PLUS => 60,
                            K_T_MIN_MINUS => -60,
                            K_T_SEK_PLUS => 10,
                            _ => -10,
                        });
                        anzeige_zeichnen(&mut z, jetzt);
                    }
                    K_T_START => {
                        match z.timer.ende_ns {
                            Some(_) => {
                                z.timer.rest_ms = z.timer.rest_ms(jetzt);
                                z.timer.ende_ns = None;
                                sys::debug_text(&format!("Uhr: Timer Pause bei {}", z.timer.text(jetzt)));
                            }
                            None if z.timer.rest_ms > 0 => {
                                z.timer.ende_ns = Some(jetzt + z.timer.rest_ms * 1_000_000);
                                sys::debug_text(&format!("Uhr: Timer läuft ({})", z.timer.text(jetzt)));
                            }
                            None => {}
                        }
                        zeichnen(&mut z);
                    }
                    K_S_START | K_S_RUNDE => {
                        if id == K_S_START {
                            z.stoppuhr.start_stopp(jetzt);
                        } else {
                            z.stoppuhr.runde_zurueck(jetzt);
                        }
                        sys::debug_text(&format!("Uhr: Stoppuhr {} ({} Runden)", stoppuhr_text(z.stoppuhr.stand_ns(jetzt)), z.stoppuhr.runden.len()));
                        zeichnen(&mut z);
                    }
                    K_T_ZURUECK => {
                        z.timer.ende_ns = None;
                        z.timer.rest_ms = u64::from(z.timer.soll_s) * 1000;
                        zeichnen(&mut z);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        // Timer abgelaufen
        if z.timer.ende_ns.is_some_and(|e| jetzt >= e) {
            z.timer.ende_ns = None;
            z.timer.rest_ms = u64::from(z.timer.soll_s) * 1000;
            KLINGELN.store(2, Relaxed);
            sys::debug_text("Uhr: Timer abgelaufen");
        }
        TIMER_REST.store(z.timer.rest_ms(jetzt).div_ceil(1000) as u32, Relaxed);
        TIMER_SOLL.store(z.timer.soll_s, Relaxed);
        TIMER_LAEUFT.store(z.timer.ende_ns.is_some(), Relaxed);
        // Klingeln beginnt (Timer oder Wecker aus der Taskleiste)
        let k = KLINGELN.load(Relaxed);
        if k != 0 && z.klingeln_seit.is_none() {
            z.klingeln_seit = Some(jetzt);
            z.letzter_ton = 0;
            z.reiter = if k == 1 { 1 } else { 2 };
            nach_vorn();
            zeichnen(&mut z);
        }
        if let Some(seit) = z.klingeln_seit {
            if jetzt.saturating_sub(seit) > 60_000_000_000 {
                // nach einer Minute von selbst still
                sys::debug_text("Uhr: Klingeln nach 60 s beendet");
                KLINGELN.store(0, Relaxed);
                z.klingeln_seit = None;
                zeichnen(&mut z);
            } else if z.letzter_ton == 0 || jetzt.saturating_sub(z.letzter_ton) >= 1_000_000_000 {
                z.letzter_ton = jetzt.max(1);
                konfig::SIGNAL.fetch_add(1, Relaxed);
            }
        } else {
            anzeige_zeichnen(&mut z, jetzt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schlummern_zur_rechten_zeit() {
        assert_eq!(schlummer_faellig(0, 1000), (false, false));
        assert_eq!(schlummer_faellig(1010, 1000), (false, false));
        assert_eq!(schlummer_faellig(1010, 1010), (true, true));
        // Gerät war kurz aus: noch klingeln; lange aus: nicht mehr
        assert_eq!(schlummer_faellig(1010, 1040), (true, true));
        assert_eq!(schlummer_faellig(1010, 1041), (false, true));
        // Uhr zurückgestellt: verfällt
        assert_eq!(schlummer_faellig(1010, 100), (false, true));
    }

    #[test]
    fn timer_stellen_und_anzeigen() {
        let mut t = Timer::default();
        t.stellen(5 * 60);
        assert_eq!(t.text(0), "05:00");
        t.stellen(-60);
        t.stellen(10);
        assert_eq!(t.text(0), "04:10");
        t.stellen(-1000);
        assert_eq!(t.text(0), "00:00");
        t.stellen(10);
        // läuft: 10 s ab 0 → nach 0,5 s zeigt er aufgerundet 10, nach 9,2 s 1
        t.ende_ns = Some(10_000_000_000);
        assert_eq!(t.text(500_000_000), "00:10");
        assert_eq!(t.text(9_200_000_000), "00:01");
        assert_eq!(t.text(11_000_000_000), "00:00");
        // während er läuft, lässt er sich nicht verstellen
        t.stellen(60);
        assert_eq!(t.soll_s, 10);
        // angehalten bei 03:20 von 05:00: +1 min → 04:20 (Dauer 06:00)
        let mut t = Timer::default();
        t.stellen(5 * 60);
        t.rest_ms = 200_000;
        t.stellen(60);
        assert_eq!((t.text(0), t.soll_s), ("04:20".to_string(), 360));
        t.stellen(-10);
        assert_eq!(t.text(0), "04:10");
        // fällt der Rest auf 0: neu mit der ganzen Dauer
        t.stellen(-5 * 60);
        assert_eq!((t.text(0), t.soll_s), ("00:50".to_string(), 50));
        let mut t = Timer::default();
        t.stellen(60);
        t.rest_ms = 5_000;
        t.stellen(-10);
        assert_eq!(t.text(0), "00:50", "Rest unter 0 → ganze Dauer");
    }

    #[test]
    fn stoppuhr_runden_und_pause() {
        let s = 1_000_000_000u64;
        let mut u = Stoppuhr::default();
        assert_eq!(stoppuhr_text(u.stand_ns(5 * s)), "00:00.0");
        u.start_stopp(10 * s);
        assert_eq!(stoppuhr_text(u.stand_ns(10 * s + 1_250_000_000)), "00:01.2");
        u.runde_zurueck(13 * s);
        u.runde_zurueck(20 * s);
        assert_eq!(u.runden, [3 * s, 10 * s]);
        // anhalten, 100 s Pause zählen nicht, weiter
        u.start_stopp(20 * s);
        assert_eq!(u.stand_ns(120 * s), 10 * s);
        u.start_stopp(120 * s);
        assert_eq!(stoppuhr_text(u.stand_ns(185 * s + 900_000_000)), "01:15.9");
        // angehalten: „Zurück“ setzt alles auf null
        u.start_stopp(130 * s);
        u.runde_zurueck(131 * s);
        assert_eq!((u.stand_ns(200 * s), u.runden.len()), (0, 0));
        // höchstens 99 Runden
        u.start_stopp(300 * s);
        for i in 0..120 {
            u.runde_zurueck(300 * s + i * s);
        }
        assert_eq!(u.runden.len(), RUNDEN_MAX);
        assert!(format!("{}. {}", RUNDEN_MAX, stoppuhr_text(u.runden[RUNDEN_MAX - 1])).chars().count() * 8 < 96);
    }
}
