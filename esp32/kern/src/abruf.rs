//! Q2: Text über HTTPS abrufen (Wetter-App). Die Firmware meldet ihren
//! Abrufer an (esp_http_client mit Zertifikatsprüfung, wie das Update); am
//! PC setzen die Tests einen eigenen. Neue Verbindungen nur mit genug
//! internem RAM (M3, wie `netz`).

use crate::schloss::Mutex;
use std::sync::{Arc, OnceLock};

/// Ein HTTPS-Abruf: (HTTP-Status, Inhalt) oder verständlicher Fehler.
pub trait Abrufer: Send + Sync {
    fn text(&self, url: &str) -> Result<(i32, String), String>;
}

static ABRUFER: OnceLock<Box<dyn Abrufer>> = OnceLock::new();

/// Abrufer anmelden (Firmware bzw. Test, einmal).
pub fn abrufer_setzen(a: Box<dyn Abrufer>) -> bool {
    crate::kern_abschnitt(|| ABRUFER.set(a).is_ok())
}

/// Text holen. Ohne Abrufer (kein WLAN-Treiber) oder ohne internen RAM
/// für TLS: Fehler in Worten.
pub fn text(url: &str) -> Result<(i32, String), String> {
    let Some(a) = ABRUFER.get() else {
        return Err(crate::sprache::t("No network", "Kein Netzwerk").into());
    };
    let frei = crate::prozess::intern_frei().min(crate::netz::TEST_INTERN_FREI.load(std::sync::atomic::Ordering::Relaxed));
    if frei < crate::netz::NETZ_RESERVE_INTERN {
        return Err(crate::sprache::t("Not enough memory for a connection", "Zu wenig Speicher für eine Verbindung").into());
    }
    // Geschützt wie Update und Sockets: ein Zwangsbeenden während TLS darf
    // den Faden nicht in esp_http_client/mbedTLS/lwIP anhalten (Sperren,
    // Socket, Puffer im Heap des Programms) – er endet nach dem Abruf
    crate::geschuetzt(|| a.text(url))
}

/// Ein Abruf in einem eigenen Faden des Programms: Es zeichnet, rollt und
/// antwortet auf Tippen, während er läuft.
pub struct Nebenher<T>(Arc<Mutex<Option<T>>>);

/// So viel Stapel (KB) braucht TLS.
pub const STAPEL_TLS: usize = 192;

impl<T: Send + 'static> Nebenher<T> {
    /// `f` wartet auf das Netz und braucht dafür `stapel_kb` Stapel. Gibt es
    /// keinen Platz für einen Faden, läuft es gleich hier.
    pub fn neu(stapel_kb: usize, f: impl FnOnce() -> T + Send + 'static) -> Nebenher<T> {
        let platz = Arc::new(Mutex::new(None));
        // (kommt der Faden nicht zustande, ist `f` noch hier)
        let f = Arc::new(Mutex::new(Some(f)));
        let (ziel, arbeit) = (platz.clone(), f.clone());
        let los = move || {
            let f = arbeit.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(f) = f {
                let neu = f();
                *ziel.lock().unwrap_or_else(|e| e.into_inner()) = Some(neu);
            }
        };
        if crate::sys::faden(stapel_kb, Box::new(los)) < 0 {
            let f = f.lock().unwrap_or_else(|e| e.into_inner()).take();
            let neu = f.map(|f| f());
            *platz.lock().unwrap_or_else(|e| e.into_inner()) = neu;
        }
        Nebenher(platz)
    }

    /// Das Ergebnis, sobald es da ist (einmal).
    pub fn fertig(&self) -> Option<T> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}
