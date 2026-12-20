#![cfg(feature = "ftp")]

use desktop::ftp::{password_matches, password_valid, store_atomic};
use std::fs;
use std::io::Cursor;
use std::sync::atomic::AtomicBool;

#[test]
fn ftp_password_requires_a_valid_length_and_ascii_alphanumeric_value() {
    assert!(password_valid("Esp32OSFTP2026"));
    assert!(!password_valid("short"));
    assert!(!password_valid("contains spaces"));
}

#[test]
fn ftp_password_comparison_rejects_a_different_password() {
    assert!(password_matches("Esp32OSFTP2026", "Esp32OSFTP2026"));
    assert!(!password_matches("Esp32OSFTP2026", "wrong"));
}

#[test]
fn ftp_atomic_store_preserves_the_old_file_when_transfer_is_disabled() {
    let base = std::env::temp_dir().join(format!("esp32os-ftp-atomic-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let target = base.join("example.bin");
    fs::write(&target, b"old").unwrap();

    let enabled = AtomicBool::new(false);
    let mut source = Cursor::new(b"partial");
    assert!(store_atomic(&target, &mut source, &enabled).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"old");

    let enabled = AtomicBool::new(true);
    let mut source = Cursor::new(b"complete");
    store_atomic(&target, &mut source, &enabled).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"complete");
    let _ = fs::remove_dir_all(&base);
}
