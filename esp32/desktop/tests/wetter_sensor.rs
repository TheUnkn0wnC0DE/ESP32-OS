#![cfg(feature = "waveshare-lcd-x")]

use kern::{KernAlloc, sys};
use pudding_core::sht3x::Measurement;
use std::time::{Duration, Instant};

#[global_allocator]
static A: KernAlloc = KernAlloc;

fn wait_for(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(8), "weather update timed out");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn sensor_area() -> Vec<u32> {
    let (w, _, pixels) = sys::foto();
    (108..155).flat_map(|y| pixels[y * w + 350..y * w + 590].to_vec()).collect()
}

#[test]
fn offline_weather_updates_when_sensor_connects_and_disconnects() {
    kern::init(&kern::PC, desktop::PROGRAMME);
    kern::fenster::bildschirm(640, 360);
    kern::skin::anwenden(kern::skin::STANDARD, 2).unwrap();
    desktop::wetter::innen_aktualisieren(None);
    kern::starte_name("wetter").unwrap();
    wait_for(|| sys::fenster_liste().iter().any(|f| f.titel == "Weather"));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!sys::tastatur_soll().0, "offline sensor view must not require a place");
    let empty = sensor_area();
    desktop::wetter::innen_aktualisieren(Some(Measurement { temperature_centi_c: 2345, humidity_centi_percent: 5600 }));
    wait_for(|| sensor_area() != empty);
    desktop::wetter::innen_aktualisieren(None);
    wait_for(|| sensor_area() == empty);
    desktop::wetter::innen_aktualisieren(Some(Measurement { temperature_centi_c: 2345, humidity_centi_percent: 5600 }));
    wait_for(|| sensor_area() != empty);
}
