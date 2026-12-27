//! Q2.3: Taskleiste mit mehreren Fenstern. Am Board passten bei 640 px nur
//! zwei Einträge (ein drittes Fenster war nicht erreichbar), die Einträge
//! standen in Stapelreihenfolge (jeder Wechsel vertauschte sie) und das
//! offene Startmenü hatte einen Eintrag „ESP32-OS“. Jetzt: alle Fenster
//! haben einen Eintrag, die Reihenfolge bleibt (nach dem Start), das Menü
//! hat keinen.
use kern::{KernAlloc, sys};
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn bis(mut f: impl FnMut() -> bool, was: &str) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(5), "Zeitüberschreitung: {was}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Knöpfe der Fenstereinträge (Kennung ab 100) im Fenster der Taskleiste.
fn eintraege(leiste: u32) -> usize {
    kern::fenster::mit_welt(|w| {
        w.slots
            .iter()
            .flatten()
            .filter(|f| f.pid == leiste)
            .filter_map(|f| f.fenster.as_ref())
            .map(|f| f.knoepfe.iter().filter(|k| !k.system && (100..200).contains(&k.id)).count())
            .sum()
    })
}

fn tippen((x, y): (i32, i32)) {
    kern::fenster::mit_welt(|w| w.maus(x, y, 1));
    std::thread::sleep(Duration::from_millis(30));
    kern::fenster::mit_welt(|w| w.maus(x, y, 0));
    std::thread::sleep(Duration::from_millis(250));
}

fn aktiv() -> Option<u32> {
    sys::fenster_liste().into_iter().find(|f| f.aktiv).map(|f| f.pid)
}

#[test]
fn alle_fenster_feste_reihenfolge_ohne_menue() {
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    let leiste = kern::starte_name("@taskbar").unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    let pids: Vec<u32> = ["rechner", "uhr", "kalender", "info"].iter().map(|p| kern::starte_name(p).unwrap()).collect();
    for &p in &pids {
        bis(|| sys::fenster_liste().iter().any(|f| f.pid == p), "Fenster");
    }
    // vier Fenster (am PC ohne WLAN-Anzeige passten vorher drei, am Board zwei)
    bis(|| eintraege(leiste) == 4, "vier Einträge");
    // feste Reihenfolge: Eintrag i holt immer dasselbe Programm (das i-te
    // gestartete), egal welches Fenster vorher oben lag
    for runde in 0..3 {
        for (i, &p) in pids.iter().enumerate() {
            let vorher = aktiv();
            tippen(desktop::shell::fenster_eintrag_mitte(i, 4));
            if vorher == Some(p) {
                // Eintrag des aktiven Fensters minimiert – noch einmal holt es
                tippen(desktop::shell::fenster_eintrag_mitte(i, 4));
            }
            assert_eq!(aktiv(), Some(p), "Runde {runde}: Eintrag {i} holt das {i}. Programm");
        }
    }
    // offenes Startmenü: kein Eintrag
    let menue = kern::starte_name("@menu").unwrap();
    bis(|| sys::fenster_liste().iter().any(|f| f.pid == menue), "Menü offen");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(eintraege(leiste), 4, "Startmenü ohne Eintrag in der Taskleiste");
    kern::beende(menue);
    // Menü eines Eintrags: Endet sein Programm, geht auch das Menü zu
    let slot = sys::fenster_liste().iter().find(|f| f.pid == pids[1]).expect("Fenster der Uhr").slot;
    let m = kern::datei::starten("/sys/@leistenmenue", &slot.to_string());
    assert!(m > 0, "Menü: {m}");
    let offen = || kern::liste().iter().any(|p| p.pid == m as u32 && !p.endet);
    bis(|| sys::fenster_liste().iter().any(|f| f.ebene != 0 && f.pid == m as u32) || !offen(), "Menü des Eintrags");
    std::thread::sleep(Duration::from_millis(600));
    assert!(offen(), "das Menü bleibt offen, solange das Programm läuft");
    kern::beende(pids[1]);
    bis(|| !offen(), "Menü zu, sobald das Programm endet");
}
