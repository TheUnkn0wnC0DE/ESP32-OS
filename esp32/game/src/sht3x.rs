//! SHT3x single-shot measurement decoding.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measurement {
    pub temperature_centi_c: i32,
    pub humidity_centi_percent: u16,
}

fn crc(bytes: &[u8]) -> u8 {
    let mut value = 0xffu8;
    for &byte in bytes {
        value ^= byte;
        for _ in 0..8 {
            value = if value & 0x80 != 0 { (value << 1) ^ 0x31 } else { value << 1 };
        }
    }
    value
}

/// Decode both words only if both Sensirion CRC-8 checks pass.
pub fn decode(data: [u8; 6]) -> Option<Measurement> {
    if crc(&data[0..2]) != data[2] || crc(&data[3..5]) != data[5] {
        return None;
    }
    let temperature = u16::from_be_bytes([data[0], data[1]]) as i32;
    let humidity = u16::from_be_bytes([data[3], data[4]]) as u32;
    Some(Measurement {
        temperature_centi_c: -4500 + (17500 * temperature + 32767) / 65535,
        humidity_centi_percent: ((10000 * humidity + 32767) / 65535) as u16,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensirion_crc_and_measurement_limits() {
        assert_eq!(crc(&[0xbe, 0xef]), 0x92);
        assert_eq!(decode([0, 0, 0x81, 0xff, 0xff, 0xac]), Some(Measurement { temperature_centi_c: -4500, humidity_centi_percent: 10000 }));
        assert_eq!(decode([0xff, 0xff, 0xac, 0, 0, 0x81]), Some(Measurement { temperature_centi_c: 13000, humidity_centi_percent: 0 }));
    }

    #[test]
    fn rejects_corruption_in_either_word() {
        assert!(decode([1, 0, 0x81, 0xff, 0xff, 0xac]).is_none());
        assert!(decode([0, 0, 0x81, 0xff, 0xfe, 0xac]).is_none());
    }
}
