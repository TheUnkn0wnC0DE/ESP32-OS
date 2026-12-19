//! Storage-loaded proportional fonts using the HATIFNT2 bitmap format.

use crate::{datei, sys};

const LIMIT: usize = 1024 * 1024;
const INVALID: i32 = -33;

pub struct Font {
    data: Vec<u8>,
    count: usize,
    pub height: u16,
    pub size: u16,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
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
        data
    }

    #[test]
    fn validates_bitmap_and_fallback() {
        let data = fixture();
        let font = Font::parse(data.clone()).unwrap();
        assert_eq!((font.size, font.height), (16, 18));
        assert!(font.glyph('?').is_some());
        assert!(font.glyph('x').is_none());
        assert!(Font::parse(data[..data.len() - 1].to_vec()).is_err());
        let mut missing = data.clone();
        missing[16..20].copy_from_slice(&u32::from('A').to_le_bytes());
        assert!(Font::parse(missing).is_err());
        let mut bad_offset = data;
        bad_offset[20] = 1;
        assert!(Font::parse(bad_offset).is_err());
    }
}

impl Font {
    pub fn load(path: &str) -> Result<Self, i32> {
        let mut info = [0; 40];
        let status = datei::info(path, &mut info);
        if status != datei::OK { return Err(-(status as i32)); }
        let size = u64::from_le_bytes(info[32..40].try_into().unwrap());
        if info[0] & 0x10 != 0 || size == 0 || size > LIMIT as u64 { return Err(INVALID); }
        let mut data = Vec::new();
        data.try_reserve_exact(size as usize).map_err(|_| -30)?;
        data.resize(size as usize, 0);
        let (status, count) = datei::lesen(path, 0, &mut data);
        if status != datei::OK || count as usize != data.len() { return Err(-(datei::FS_FEHLER as i32)); }
        Self::parse(data)
    }

    pub fn parse(data: Vec<u8>) -> Result<Self, i32> {
        if data.len() < 16 || data.len() > LIMIT || &data[..8] != b"HATIFNT2" { return Err(INVALID); }
        let size = u16::from_le_bytes([data[8], data[9]]);
        let height = u16::from_le_bytes([data[10], data[11]]);
        let count = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
        if size == 0 || height == 0 || height > 256 || count == 0 || count > 4096 { return Err(INVALID); }
        let base = 16 + count * 20;
        if base > data.len() { return Err(INVALID); }
        let mut previous = None;
        let mut bitmap_offset = 0usize;
        for record in data[16..base].chunks_exact(20) {
            let code = u32::from_le_bytes(record[..4].try_into().unwrap());
            let offset = u32::from_le_bytes(record[4..8].try_into().unwrap()) as usize;
            let len = (usize::from(record[10]) * usize::from(record[11])).div_ceil(2);
            if char::from_u32(code).is_none() || previous.is_some_and(|p| code <= p)
                || offset != bitmap_offset || record[16..20] != [0; 4] { return Err(INVALID); }
            bitmap_offset = bitmap_offset.checked_add(len).ok_or(INVALID)?;
            previous = Some(code);
        }
        if base.checked_add(bitmap_offset) != Some(data.len()) { return Err(INVALID); }
        let font = Self { data, count, height, size };
        if font.glyph('?').is_none() { return Err(INVALID); }
        Ok(font)
    }

    fn glyph(&self, character: char) -> Option<&[u8]> {
        let records = &self.data[16..16 + self.count * 20];
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let middle = (low + high) / 2;
            let code = u32::from_le_bytes(records[middle * 20..middle * 20 + 4].try_into().unwrap());
            if code < character as u32 { low = middle + 1; } else { high = middle; }
        }
        let index = low;
        if index == self.count || u32::from_le_bytes(records[index * 20..index * 20 + 4].try_into().unwrap()) != character as u32 {
            return None;
        }
        Some(&records[index * 20..(index + 1) * 20])
    }

    pub fn draw(&self, mut x: i32, y: i32, text: &str, color: u32) -> i32 {
        let start_x = x;
        let base = 16 + self.count * 20;
        for character in text.chars().take_while(|c| !matches!(c, '\n' | '\r')) {
            let record = self.glyph(character).or_else(|| self.glyph('?')).unwrap();
            let offset = u32::from_le_bytes(record[4..8].try_into().unwrap()) as usize;
            let width = usize::from(record[10]);
            let height = usize::from(record[11]);
            let dx = i16::from_le_bytes([record[12], record[13]]) as i32;
            let dy = i16::from_le_bytes([record[14], record[15]]) as i32;
            let len = (width * height).div_ceil(2);
            let gx = x.saturating_add(dx);
            let gy = y.saturating_add(dy);
            if (-65536..=65536).contains(&gx) && (-65536..=65536).contains(&gy) {
                sys::maske4(&self.data[base + offset..base + offset + len], gx, gy, width, height, color);
            }
            x = x.saturating_add(u16::from_le_bytes([record[8], record[9]]) as i32);
        }
        x.saturating_sub(start_x)
    }
}
