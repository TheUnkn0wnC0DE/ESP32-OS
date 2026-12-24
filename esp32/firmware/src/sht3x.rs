//! Z163: Fühler SHT3x (Temperatur, Luftfeuchte) am I²C-Bus der Platine,
//! Adresse 0x44. Gesucht wird er einmal beim Start: ohne ihn läuft hier
//! nichts. Nach erni4711.

use crate::board::I2C_HZ;
use crate::hw;
use crate::i2c::{Bus, Device};
use desktop::fuehler::{entschluesseln, setzen};

const ADRESSE: u8 = 0x44;
/// Einzelmessung, hohe Genauigkeit, ohne Takt anzuhalten (15 ms).
const MESSEN: [u8; 2] = [0x24, 0x00];
const TAKT_MS: u64 = 5000;
/// So oft darf eine Messung misslingen, bevor der Wert verschwindet.
const GEDULD: u32 = 3;

struct Fuehler(Device);
// SAFETY: ESP-IDF sperrt den Bus je Übertragung; das Gerät gehört nur dem
// Faden unten, der Bus lebt bis zum Ausschalten.
unsafe impl Send for Fuehler {}

pub fn starten(bus: &Bus) {
    if !bus.probe(ADRESSE) {
        return;
    }
    let fuehler = match bus.device(ADRESSE, I2C_HZ) {
        Ok(d) => Fuehler(d),
        Err(e) => return log::warn!("SHT3x: {e}"),
    };
    log::info!("SHT3x gefunden (0x{ADRESSE:02x})");
    hw::spawn_pinned_psram(c"sht3x", 0, 5, 4096, move || {
        let f = fuehler;
        let mut daneben = 0;
        loop {
            let mut d = [0u8; 6];
            let geht = f.0.write(&MESSEN) && {
                hw::delay_ms(20);
                f.0.read(&mut d)
            };
            match entschluesseln(d).filter(|_| geht) {
                Some(m) => {
                    daneben = 0;
                    setzen(Some(m));
                }
                None => {
                    daneben += 1;
                    if daneben == GEDULD {
                        log::warn!("SHT3x antwortet nicht mehr");
                        setzen(None);
                    }
                }
            }
            hw::delay_ms(TAKT_MS);
        }
    });
}
