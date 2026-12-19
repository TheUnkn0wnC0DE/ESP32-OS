//! Z18 (Review 19.12.): mehr Fenster, als Einträge in die Taskleiste
//! passen. Vorher hatten die übrigen gar keinen Eintrag – minimiert waren
//! sie nicht mehr zu erreichen. Jetzt wird der letzte Platz „+N“, jeder Tipp
//! darauf holt das nächste verdeckte Fenster nach vorn (reihum).
use kern::{KernAlloc, sys};
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn bis(mut f: impl FnMut() -> bool, was: &str) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(8), "Zeitüberschreitung: {was}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Knöpfe der Taskleiste: Fenstereinträge (100..) und Mitte von „+N“.
fn knoepfe(leiste: u32) -> (usize, Option<(i32, i32)>) {
    kern::fenster::mit_welt(|w| {
        let mut n = 0;
        let mut mehr = None;
        for f in w.slots.iter().flatten().filter(|f| f.pid == leiste) {
            let Some(fe) = f.fenster.as_ref() else { continue };
            for k in fe.knoepfe.iter().filter(|k| !k.system) {
                if (100..200).contains(&k.id) {
                    n += 1;
                }
                if k.id == desktop::shell::KNOPF_MEHR {
                    mehr = Some((fe.x + k.x + k.w / 2, fe.y + k.y + k.h / 2));
                }
            }
        }
        (n, mehr)
    })
}

fn tippen((x, y): (i32, i32)) {
    kern::fenster::mit_welt(|w| w.maus(x, y, 1));
    std::thread::sleep(Duration::from_millis(30));
    kern::fenster::mit_welt(|w| w.maus(x, y, 0));
    std::thread::sleep(Duration::from_millis(300));
}

fn aktiv() -> Option<u32> {
    sys::fenster_liste().into_iter().find(|f| f.aktiv && !f.minimiert).map(|f| f.pid)
}

#[test]
fn ueberzaehlige_fenster_ueber_plus_n() {
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    desktop::shell::anwendungen_setzen(&desktop::anwendungen());
    let leiste = kern::starte_name("@taskbar").unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    let programme = ["rechner", "uhr", "kalender", "info", "umrechner", "zahlenschieber", "minenfeld", "sudoku", "vier"];
    let mut pids = Vec::new();
    for p in programme {
        let pid = kern::starte_name(p).unwrap();
        bis(|| sys::fenster_liste().iter().any(|f| f.pid == pid), p);
        pids.push(pid);
    }
    // PC ohne Akku und WLAN: 416 px frei, Einträge 56 px → 7 Plätze: 6
    // Einträge und „+3“
    bis(|| knoepfe(leiste).0 == 6 && knoepfe(leiste).1.is_some(), "6 Einträge und +N");
    std::thread::sleep(Duration::from_millis(300));
    let (w, h, px) = sys::foto();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/erwartet");
    desktop::bild_schreiben(&dir.join("z18_taskleiste_plus.png"), &spatz::image::encode_png(w, h, &px));
    // alle verdeckten minimieren: ohne „+N“ wären sie nicht mehr erreichbar
    let verdeckt = &pids[6..];
    for &p in verdeckt {
        assert!(sys::minimieren(1, p) != u32::MAX);
    }
    bis(|| verdeckt.iter().all(|&p| sys::fenster_liste().iter().any(|f| f.pid == p && f.minimiert)), "minimiert");
    // „+N“ reihum: sudoku, minenfeld … in Startreihenfolge, dann von vorn
    let mehr = knoepfe(leiste).1.expect("+N");
    for runde in 0..2 {
        for &p in verdeckt {
            tippen(mehr);
            bis(|| aktiv() == Some(p), &format!("Runde {runde}: +N holt {p}"));
        }
    }
    // ein Fenster weniger: alle haben wieder einen Eintrag (7 ≤ 7 Plätze)
    kern::zwangsbeenden(pids[8], 2000);
    kern::zwangsbeenden(pids[7], 2000);
    bis(|| knoepfe(leiste) == (7, None), "7 Einträge ohne +N");

    desktop::konfig::AKKU.store(100, std::sync::atomic::Ordering::Relaxed);
    desktop::konfig::TASKLEISTE_SPEICHER.store(true, std::sync::atomic::Ordering::Relaxed);
    for &p in &pids[3..7] {
        assert!(sys::minimieren(1, p) != u32::MAX);
    }
    bis(|| pids[3..7].iter().all(|&p| sys::fenster_liste().iter().any(|f| f.pid == p && f.minimiert)), "mit Speicher minimiert");
    let mut mehr = None;
    bis(|| {
        let (n, punkt) = knoepfe(leiste);
        mehr = punkt.filter(|_| n == 3);
        mehr.is_some()
    }, "Speicher, Akku und +N");
    let mehr = mehr.expect("+N mit Speicheranzeige");
    for &p in &pids[3..7] {
        tippen(mehr);
        bis(|| aktiv() == Some(p), &format!("+N mit Speicheranzeige holt {p}"));
    }
}
