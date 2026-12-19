//! Optional SHT3x at its default I²C address.

use crate::board::I2C_HZ;
use crate::hw;
use crate::i2c::{Bus, Device};
use esp_idf_svc::sys::{self, EspError, esp};
use pudding_core::sht3x::{Measurement, decode};

const ADDRESS: u8 = 0x44;

struct Sensor {
    bus: sys::i2c_master_bus_handle_t,
    device: Device,
}

// SAFETY: The bus lives for the program's lifetime; ESP-IDF serializes master
// probe, transmit and receive operations, and only this thread owns the device.
unsafe impl Send for Sensor {}

impl Sensor {
    fn measure(&self) -> Result<Option<Measurement>, String> {
        // SAFETY: The bus remains valid and is shared through ESP-IDF's bus lock.
        match esp!(unsafe { sys::i2c_master_probe(self.bus, ADDRESS as u16, 30) }) {
            Ok(()) => {}
            Err(e) if e.code() == sys::ESP_ERR_NOT_FOUND as i32 => return Ok(None),
            Err(e) => return Err(format!("probe: {e}")),
        }
        self.device.try_write(&[0x24, 0x00]).map_err(|e| format!("start: {e}"))?;
        hw::delay_ms(20);
        let mut data = [0u8; 6];
        self.device.read(&mut data).map_err(|e| format!("read: {e}"))?;
        decode(data).map(Some).ok_or_else(|| "CRC mismatch".to_string())
    }
}

pub fn start(bus: &Bus, update: impl Fn(Option<Measurement>) + Send + 'static) -> Result<(), EspError> {
    let sensor = Sensor { bus: bus.handle(), device: bus.device(ADDRESS, I2C_HZ)? };
    hw::spawn_pinned(c"sht3x", 0, 5, 4096, move || {
        let mut state = String::new();
        loop {
            match sensor.measure() {
                Ok(Some(reading)) => {
                    if state != "connected" {
                        log::info!("SHT3x found at 0x{ADDRESS:02x}");
                        state = "connected".into();
                    }
                    update(Some(reading));
                }
                result => {
                    update(None);
                    match result {
                        Ok(None) if state != "not connected" => {
                            log::info!("SHT3x not connected");
                            state = "not connected".into();
                        }
                        Err(e) if e != state => {
                            log::warn!("SHT3x: {e}");
                            state = e;
                        }
                        _ => {}
                    }
                }
            }
            hw::delay_ms(5000);
        }
    });
    Ok(())
}
