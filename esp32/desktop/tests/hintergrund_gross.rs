//! Hintergrundbild aus einem grossen Handyfoto (PC): derselbe Weg wie die
//! Einstellungen (`shell::hintergrund_waehlen`) in einem Programm mit genau
//! deren Heap aus `desktop::PROGRAMME`. Das 12-MP-JPEG packt „@hintergrund“
//! aus – passt es in dessen Heap?

use kern::{KernAlloc, ProgrammEintrag};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

static ERGEBNIS: OnceLock<[Result<(), String>; 2]> = OnceLock::new();

fn programm() {
    let mut gewartet = 0;
    let gut = desktop::shell::hintergrund_waehlen("/sd0/1/foto_12mp.jpg", &mut || gewartet += 1);
    assert!(gewartet > 0);
    let fehlt = desktop::shell::hintergrund_waehlen("/sd0/1/gibt_es_nicht.jpg", &mut || ());
    // (das Ergebnis überlebt das Programm)
    kern::kern_abschnitt(|| _ = ERGEBNIS.set([gut.clone(), fehlt.clone()]));
}

#[test]
fn hintergrund_aus_12mp_foto_im_heap_der_einstellungen() {
    let wurzel = std::env::temp_dir().join(format!("esp32os_hg_gross_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&wurzel);
    std::fs::create_dir_all(wurzel.join("settings")).unwrap();
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::datei::einhaengen("/sys", &wurzel);
    kern::datei::einhaengen("/sd0/1", Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/gross"));
    let heap_kb = desktop::PROGRAMME.iter().find(|e| e.name == "einstellungen").expect("einstellungen").heap_kb;
    let e: &'static ProgrammEintrag = Box::leak(Box::new(ProgrammEintrag { name: "hg_test", heap_kb, bild_kb: 0, stapel_kb: 48, start: programm }));
    kern::starte(e).expect("Start mit dem Heap der Einstellungen");
    let t = Instant::now();
    while ERGEBNIS.get().is_none() {
        assert!(t.elapsed() < Duration::from_secs(30), "Zeitüberschreitung");
        std::thread::sleep(Duration::from_millis(20));
    }
    let [gut, fehlt] = ERGEBNIS.get().unwrap();
    assert_eq!(gut, &Ok(()), "Foto geladen und gespeichert");
    assert!(fehlt.as_ref().is_err_and(|f| !f.is_empty()), "fehlende Datei mit Grund: {fehlt:?}");
    assert!(desktop::konfig::hintergrund() == desktop::konfig::Hintergrund::Bild("/sd0/1/foto_12mp.jpg".into()), "die fehlende Datei ändert nichts");
    // in den Punkten des Displays, nicht nur in seiner Form
    let d = desktop::konfig::hintergrund_jpeg().expect("vorbereitetes Bild");
    assert_eq!(kolibri::dekoder::masse(&d), Some((640, 360)));
    std::fs::remove_dir_all(&wurzel).ok();
}
