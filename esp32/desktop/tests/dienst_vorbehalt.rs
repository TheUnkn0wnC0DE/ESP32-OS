//! Extremtest 6.12. (Guition): viele Programme offen, dann ein grosses –
//! die Programme nahmen den System-Heap bis auf die Reserve, danach bekam
//! das Startmenü kein Fenster mehr („@menu: Speicher voll“). Jetzt lassen
//! gewöhnliche Programme den Diensten `VORBEHALT_DIENSTE` frei: das
//! Programm endet sauber mit „Speicher voll“, das Startmenü geht weiter.
#![cfg(target_pointer_width = "32")]
use desktop::gesten::Gesten;
use kern::KernAlloc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

#[global_allocator]
static A: KernAlloc = KernAlloc;

const START: (i32, i32) = (40, 340);

#[test]
fn startmenue_trotz_knappem_speicher() {
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    kern::starte_name("@start").unwrap();
    std::thread::sleep(Duration::from_millis(2000));
    let _ = kern::neue_abstuerze();
    // System-Heap knapp: über der Start-Reserve, aber nicht genug für ein
    // grosses Fenster plus Vorbehalt der Dienste
    kern::grafik::TEST_SYSTEM_FREI.store(kern::grafik::RESERVE + kern::grafik::VORBEHALT_DIENSTE + 16 * 1024, Relaxed);
    kern::starte_name("dateimanager").unwrap();
    std::thread::sleep(Duration::from_millis(800));
    kern::aufraeumen();
    let a = kern::neue_abstuerze();
    assert!(a.iter().any(|(n, e)| *n == "dateimanager" && *e == kern::Ende::SpeicherVoll), "Dateimanager endet sauber: {a:?}");
    // Startmenü öffnet trotzdem
    let mut g = Gesten::default();
    let mut t = 5000u64;
    g.schritt(t, [Some(START), None]);
    t += 100;
    g.schritt(t, [None, None]);
    for _ in 0..8 {
        t += 20;
        g.schritt(t, [None, None]);
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(800));
    kern::aufraeumen();
    let a = kern::neue_abstuerze();
    assert!(a.is_empty(), "keine Abstürze: {a:?}");
    assert!(kern::liste().iter().any(|p| p.name == "@menu"), "Startmenü offen");
    kern::grafik::TEST_SYSTEM_FREI.store(usize::MAX, Relaxed);
}
