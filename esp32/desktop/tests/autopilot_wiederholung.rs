//! Q2.1: Autopilot-Block „a:b:n:7“ – die Einträge von a bis vor b laufen
//! n-mal hintereinander, spätere Einträge rücken nach hinten. So passt ein
//! 10-Minuten-Lauf (Schnelltippen) als kurzes Muster in die Firmware.
use core::sync::atomic::{AtomicU64, Ordering};
use kern::KernAlloc;
use konsole::Spiel;

#[global_allocator]
static A: KernAlloc = KernAlloc;

static UHR_US: AtomicU64 = AtomicU64::new(0);
/// Eigene Uhr je Test (die Tests laufen parallel).
static UHR2_US: AtomicU64 = AtomicU64::new(0);

#[test]
fn block_wird_wiederholt() {
    let mut d = desktop::Desktop::neu(|| UHR_US.load(Ordering::SeqCst));
    // Block 100..200: Finger auf bei 100, weg bei 150; 3 Runden (Periode 100);
    // danach 700/750 → 900/950
    d.autopilot("100:10:10:1,150:0:0:0,100:200:3:7,700:20:20:1,750:0:0:0");
    let mut bei = |ms: u64| {
        UHR_US.store(ms * 1000, Ordering::SeqCst);
        d.fremde_eingabe()
    };
    let erwartet = [
        (99, false),
        (100, true),
        (149, true),
        (150, false),
        (200, true),
        (250, false),
        (300, true),
        (350, false),
        (400, false),
        (700, false),
        (899, false),
        (900, true),
        (950, false),
    ];
    for (ms, soll) in erwartet {
        assert_eq!(bei(ms), soll, "bei {ms} ms");
    }
}

#[test]
fn ohne_block_wie_bisher() {
    let mut d = desktop::Desktop::neu(|| UHR2_US.load(Ordering::SeqCst));
    d.autopilot("100:10:10:1,150:0:0:0");
    UHR2_US.store(100_000, Ordering::SeqCst);
    assert!(d.fremde_eingabe());
    UHR2_US.store(150_000, Ordering::SeqCst);
    assert!(!d.fremde_eingabe());
}
