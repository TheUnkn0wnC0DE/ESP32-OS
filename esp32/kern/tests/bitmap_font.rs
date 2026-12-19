use kern::{KernAlloc, ProgrammEintrag, native, sys};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[global_allocator]
static ALLOCATOR: KernAlloc = KernAlloc;
static STAGE: AtomicUsize = AtomicUsize::new(0);

fn program() {
    let missing = b"missing.hbf";
    let mut font = std::ptr::null_mut();
    assert!(unsafe { (native::API.font_load)(missing.as_ptr(), missing.len() as u32, &mut font) } < 0);
    assert!(font.is_null());
    let invalid = b"invalid.hbf";
    assert!(unsafe { (native::API.font_load)(invalid.as_ptr(), invalid.len() as u32, &mut font) } < 0);
    assert!(font.is_null());
    let name = b"test.hbf";
    assert_eq!(unsafe { (native::API.font_load)(name.as_ptr(), name.len() as u32, &mut font) }, 0);
    assert!(!font.is_null());
    sys::neuzeichnen(1);
    sys::fenster(99, 99, 0x01000000, 0, Some("font test"));
    let text = b"?x";
    assert_eq!(unsafe { (native::API.font_draw)(font, 10, 10, 0xff0000, text.as_ptr(), text.len() as u32) }, 12);
    assert!(unsafe { (native::API.font_draw)(font, i32::MAX, 10, 0xff0000, text.as_ptr(), text.len() as u32) } < 0);
    assert_eq!(unsafe { (native::API.font_draw)(font, -1, 0, 0xff0000, text.as_ptr(), text.len() as u32) }, 12);
    unsafe { (native::API.font_free)(font) };
    sys::neuzeichnen(2);
    STAGE.store(1, Ordering::SeqCst);
    while STAGE.load(Ordering::SeqCst) == 1 { sys::warten(1); }
}

static PROGRAMS: &[ProgrammEintrag] = &[
    ProgrammEintrag { name: "font-test", heap_kb: 512, stapel_kb: 64, start: program },
];

#[test]
fn native_app_loads_draws_and_releases_shared_font() {
    let root = std::env::temp_dir().join(format!("esp32os-font-{}", std::process::id()));
    let fonts = root.join("fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    let mut data = b"HATIFNT2".to_vec();
    data.extend(16u16.to_le_bytes());
    data.extend(18u16.to_le_bytes());
    data.extend(1u32.to_le_bytes());
    data.extend(u32::from('?').to_le_bytes());
    data.extend(0u32.to_le_bytes());
    data.extend(6u16.to_le_bytes());
    data.extend([1, 1]);
    data.extend(0i16.to_le_bytes());
    data.extend(0i16.to_le_bytes());
    data.extend(0u32.to_le_bytes());
    data.push(0xf0);
    std::fs::write(fonts.join("test.hbf"), data).unwrap();
    std::fs::write(fonts.join("invalid.hbf"), b"not a font").unwrap();
    kern::init(&kern::PC, PROGRAMS);
    kern::datei::einhaengen("/sys", &root);
    kern::fenster::bildschirm(640, 360);
    let pid = kern::starte_name("font-test").unwrap();
    let start = Instant::now();
    while STAGE.load(Ordering::SeqCst) != 1 {
        assert!(start.elapsed() < Duration::from_secs(5), "font program did not finish drawing");
        std::thread::sleep(Duration::from_millis(5));
    }
    kern::fenster::mit_welt(|world| {
        let info = world.fenster_liste().into_iter().find(|f| f.pid == pid).unwrap();
        let window = world.slots[info.slot].as_ref().unwrap().fenster.as_ref().unwrap();
        let mut buffer = window.buf.clone();
        let z = kern::grafik::Zeichner::neu(&mut buffer);
        assert_eq!(z.lesen(10, 10), 0xff0000);
        assert_eq!(z.lesen(16, 10), 0xff0000);
    });
    STAGE.store(2, Ordering::SeqCst);
    while kern::ende_von(pid).is_none() {
        assert!(start.elapsed() < Duration::from_secs(5), "font program did not exit");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::remove_file(fonts.join("test.hbf")).unwrap();
    std::fs::remove_file(fonts.join("invalid.hbf")).unwrap();
    std::fs::remove_dir(fonts).unwrap();
    std::fs::remove_dir(root).unwrap();
}
