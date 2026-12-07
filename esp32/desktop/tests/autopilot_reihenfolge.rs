//! Extremtest 6.12. (Review): Autopilot-Befehle mit derselben Zeit laufen
//! in der Reihenfolge des Ablaufs. Vorher liefen sie umgekehrt (abgearbeitet
//! wird vom Ende der absteigend sortierten Liste): „!start“ kam vor dem
//! „!log szenario …“, seine Log-Zeilen landeten im vorigen Szenario.
use core::sync::atomic::{AtomicU64, Ordering};
use kern::KernAlloc;
use konsole::Spiel;
use pudding_core::input::Input;
use std::sync::Mutex;

#[global_allocator]
static A: KernAlloc = KernAlloc;

static UHR_US: AtomicU64 = AtomicU64::new(0);
static ZEILEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn mitschreiben(z: &str) {
    if let Some(r) = z.strip_prefix("EXTREM: reihe ") {
        ZEILEN.lock().unwrap().push(r.to_string());
    }
}

#[test]
fn gleiche_zeit_in_ablauf_reihenfolge() {
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    kern::sys::debug_ausgabe_setzen(mitschreiben);
    let mut d = desktop::Desktop::neu(|| UHR_US.load(Ordering::SeqCst));
    d.autopilot("100:!log reihe a,100:!log reihe b,50:!log reihe vorher,100:!log reihe c,200:!log reihe danach");
    let eingabe = Input::default();
    UHR_US.store(300_000, Ordering::SeqCst);
    d.update(&eingabe, 0.016);
    assert_eq!(*ZEILEN.lock().unwrap(), ["vorher", "a", "b", "c", "danach"]);
}
