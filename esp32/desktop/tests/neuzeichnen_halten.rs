//! Q2.2 (PC): Zwischen „Neuzeichnen beginnen“ (12.1) und „beenden“ (12.2)
//! übernimmt der Bildschirm ein Fenster nicht – ein halb gezeichnetes
//! Fenster kommt nie auf den Schirm. Ein Programm, das 12.2 nicht aufruft,
//! hält den Schirm höchstens 100 ms an.
use core::sync::atomic::{AtomicU32, Ordering};
use kern::{KernAlloc, ProgrammEintrag, sys};
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

/// 0 = warten, 1 = rot (halb) → grün, 2 = rot ohne 12.2
static SCHRITT: AtomicU32 = AtomicU32::new(0);
/// Programm ist mit dem Schritt fertig
static FERTIG: AtomicU32 = AtomicU32::new(0);

const ROT: u32 = 0xFF0000;
const GRUEN: u32 = 0x00FF00;
const WEISS: u32 = 0xFFFFFF;

fn maler() {
    sys::neuzeichnen(1);
    sys::fenster(100 << 16 | 199, 100 << 16 | 99, 0x01_000000 | WEISS, 0, None);
    sys::neuzeichnen(2);
    loop {
        match SCHRITT.swap(0, Ordering::SeqCst) {
            1 => {
                sys::neuzeichnen(1);
                sys::rechteck(200, 100, ROT);
                std::thread::sleep(Duration::from_millis(60));
                sys::rechteck(200, 100, GRUEN);
                sys::neuzeichnen(2);
                FERTIG.store(1, Ordering::SeqCst);
            }
            2 => {
                sys::neuzeichnen(1);
                sys::rechteck(200, 100, ROT);
                FERTIG.store(2, Ordering::SeqCst);
                // 12.2 kommt nie
                loop {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

static P: &[ProgrammEintrag] = &[ProgrammEintrag { name: "maler", heap_kb: 256, stapel_kb: 64, start: maler }];

/// Farbe in der Mitte des Fensters im zuletzt zusammengesetzten Bild.
fn mitte(s: &mut sys::Schirm, i: &mut usize) -> u32 {
    if let Some(n) = s.aktualisieren() {
        *i = n;
    }
    let p = &s.puffer[*i];
    kern::grafik::von565(p.px[150 * p.w + 200]) & 0xFF_FFFF
}

#[test]
fn halb_gezeichnetes_fenster_nie_sichtbar() {
    kern::init(&kern::PC, P);
    kern::fenster::bildschirm(640, 360);
    kern::starte_name("maler").unwrap();
    let mut s = sys::Schirm::default();
    let mut i = 0;
    let t = Instant::now();
    while mitte(&mut s, &mut i) != WEISS {
        assert!(t.elapsed() < Duration::from_secs(3), "Fenster erscheint");
        std::thread::sleep(Duration::from_millis(2));
    }
    // 1) rot (halb) → grün: rot nie, danach grün
    SCHRITT.store(1, Ordering::SeqCst);
    let t = Instant::now();
    let mut gesehen = Vec::new();
    loop {
        let c = mitte(&mut s, &mut i);
        assert_ne!(c, ROT, "halb gezeichnetes Fenster sichtbar nach {:?}", t.elapsed());
        if gesehen.last() != Some(&c) {
            gesehen.push(c);
        }
        if FERTIG.load(Ordering::SeqCst) == 1 && c == GRUEN {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(3), "grün erscheint (gesehen {gesehen:x?})");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(gesehen, [WEISS, GRUEN], "nur ganze Bilder");
    // 2) ohne 12.2: nach höchstens 100 ms (+ Spielraum) trotzdem sichtbar
    SCHRITT.store(2, Ordering::SeqCst);
    while FERTIG.load(Ordering::SeqCst) != 2 {
        std::thread::sleep(Duration::from_millis(1));
    }
    let t = Instant::now();
    while mitte(&mut s, &mut i) != ROT {
        assert!(t.elapsed() < Duration::from_millis(400), "Fenster ohne 12.2 hält den Schirm nicht an");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(t.elapsed() >= Duration::from_millis(60), "erst nach der Haltezeit sichtbar ({:?})", t.elapsed());
}
