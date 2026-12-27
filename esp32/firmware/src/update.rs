//! Updates über WLAN (U1): GitHub-Release als `kern::aktualisierung::Quelle`.
//! Abfrage `https://api.github.com/repos/<REPO>/releases/latest`, Dateien
//! `esp32os.bin` und `esp32os.bin.sha256` des Releases; HTTPS immer mit
//! Zertifikatsprüfung (`komponenten/esp32os/update.c`).

use core::ffi::{c_char, c_int, c_void};
use kern::aktualisierung::{Fortschritt, abgebrochen};
use std::ffi::CString;

/// Release repository, per board ([`crate::board::UPDATE_REPO`]); override at
/// build time with `ESP32OS_UPDATE_REPO=owner/name`. Without one there are no
/// updates over Wi-Fi. Each board only takes its own files
/// ([`crate::board::DATEI_PRAEFIX`]: `esp32os.bin` resp.
/// `guition-esp32os.bin`, the same for the app store images).
pub const REPO: Option<&str> = match option_env!("ESP32OS_UPDATE_REPO") {
    Some(r) => Some(r),
    None => crate::board::UPDATE_REPO,
};

/// Development builds only (`ESP32OS_UPDATE_QUELLE=http://PC:PORT`): local
/// test source instead of GitHub – `<QUELLE>/releases/latest` answers like
/// the GitHub API, plain HTTP is allowed for it. `bauen_flashen.ps1
/// -Release` refuses every `ESP32OS_*` variable, so a release never has it.
pub const QUELLE: Option<&str> = option_env!("ESP32OS_UPDATE_QUELLE");

/// Updates and app store available (repository or local test source)?
pub fn verfuegbar() -> bool {
    REPO.is_some() || QUELLE.is_some()
}

/// Address of the newest release (GitHub API or the local test source).
fn neueste_url() -> Result<String, String> {
    match (QUELLE, REPO) {
        (Some(q), _) => Ok(format!("{}/releases/latest", q.trim_end_matches('/'))),
        (None, Some(r)) => Ok(format!("https://api.github.com/repos/{r}/releases/latest")),
        (None, None) => Err(kern::sprache::t("Updates are not available here.", "Updates gibt es hier nicht.").into()),
    }
}

unsafe extern "C" {
    fn esp32os_https_text(url: *const c_char, json: c_int, puffer: *mut c_char, max: c_int, status: *mut c_int) -> c_int;
    fn esp32os_ota_von_url(
        url: *const c_char,
        label: *const c_char,
        sha: *const u8,
        fortschritt: unsafe extern "C" fn(c_int, *mut c_void) -> c_int,
        kontext: *mut c_void,
    ) -> c_int;
    fn esp32os_boot_platz(aus: *mut c_char, n: c_int) -> c_int;
    fn esp32os_bild_von_url(
        url: *const c_char,
        label: *const c_char,
        sha: *const u8,
        fortschritt: unsafe extern "C" fn(c_int, *mut c_void) -> c_int,
        kontext: *mut c_void,
        startplatz: c_int,
    ) -> c_int;
    fn esp32os_bild_loeschen(label: *const c_char) -> c_int;
    fn esp32os_bild_vorhanden(label: *const c_char, fassung: *mut c_char) -> c_int;
}

/// Startplatz für den nächsten Neustart (sicher auch aus Fäden mit
/// PSRAM-Stapel, siehe update.c).
pub fn boot_platz() -> String {
    let mut b = [0 as c_char; 20];
    // SAFETY: Puffer und Länge passen.
    unsafe { esp32os_boot_platz(b.as_mut_ptr(), b.len() as c_int) };
    let t: Vec<u8> = b.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&t).into_owned()
}

/// Was ein negativer Fehler aus `esp32os_https_text` (negierter esp_err_t von
/// esp_http_client_open bzw. -1/-2 aus update.c) für den Nutzer heisst; die
/// Zahl steht nur im Log. Alle Sätze passen in eine Zeile (App-Store).
fn verbindungsfehler(n: c_int) -> &'static str {
    use kern::sprache::t;
    match n {
        // ESP_ERR_HTTP_CONNECT: Namensauflösung, TCP oder TLS gescheitert
        -0x7002 => t(
            "The server cannot be reached. Does this Wi-Fi have internet access?",
            "Der Server ist nicht erreichbar. Hat dieses WLAN Internet?",
        ),
        // ESP_ERR_HTTP_CONNECTING / ESP_ERR_HTTP_EAGAIN
        -0x7006 | -0x7007 => t("The server is not answering. Try again later.", "Der Server antwortet nicht. Versuche es später nochmals."),
        // zu viele Weiterleitungen, zu grosse Antwort
        -0x7001 | -2 | ZU_GROSS => unerwartet(),
        _ => unterbrochen(),
    }
}

fn unterbrochen() -> &'static str {
    kern::sprache::t("The connection was interrupted. Try again.", "Die Verbindung brach ab. Versuche es nochmals.")
}

fn unerwartet() -> &'static str {
    kern::sprache::t("Unexpected answer from the server. Try again later.", "Unerwartete Antwort vom Server. Versuche es später nochmals.")
}

/// Text zu einem HTTP-Status, mit dem es nicht weitergeht; die Zahl steht nur
/// im Log.
fn statusfehler(status: i32) -> String {
    log::warn!("UPDATE: HTTP {status}");
    match status {
        // GitHub zählt die Anfragen je Stunde und Anschluss
        403 | 429 => kern::sprache::t("Too many requests. Try again in an hour.", "Zu viele Anfragen. Versuche es in einer Stunde nochmals."),
        500..=599 => kern::sprache::t("The server has a problem. Try again later.", "Der Server hat eine Störung. Versuche es später nochmals."),
        _ => unerwartet(),
    }
    .into()
}

/// Die Prüfsumme fehlt oder ist unlesbar.
fn ungeprueft() -> String {
    kern::sprache::t("The download cannot be verified right now. Try again later.", "Der Download lässt sich gerade nicht prüfen. Versuche es später.").into()
}

/// Text zu Fehlern, die nur ein falscher Aufruf auslöst.
fn fehlgeschlagen() -> String {
    kern::sprache::t("Could not be installed. Try again.", "Liess sich nicht installieren. Versuche es nochmals.").into()
}

/// Antwort passte nicht in den Puffer (update.c, ESP32OS_ZU_GROSS).
const ZU_GROSS: c_int = -0x7F01;

/// Text über HTTPS holen: (HTTP-Status, Inhalt).
pub fn https_text(url: &str, json: bool) -> Result<(i32, String), String> {
    let u = CString::new(url).map_err(|_| kern::sprache::t("The address is not valid.", "Die Adresse ist ungültig.").to_string())?;
    // Über 16 KB: im PSRAM (Release-JSON mit Dateiliste wird gross). Z21:
    // passt die Antwort nicht, einmal mit 512 KB – nie still abgeschnitten
    let mut puffer = Vec::new();
    let mut status = 0;
    let mut n = ZU_GROSS;
    for groesse in [64 * 1024, 512 * 1024] {
        puffer = vec![0u8; groesse];
        // SAFETY: Puffer und Länge passen, Zeichenkette gültig.
        n = unsafe { esp32os_https_text(u.as_ptr(), c_int::from(json), puffer.as_mut_ptr().cast(), puffer.len() as c_int, &mut status) };
        if n != ZU_GROSS {
            break;
        }
    }
    if n < 0 {
        log::warn!("HTTPS: Fehler {n}");
        return Err(verbindungsfehler(n).into());
    }
    puffer.truncate(n as usize);
    // (ältere Nachrichten-Feeds kommen in ISO-8859-1 oder Windows-1252)
    Ok((status, desktop::musikinfo::fremder_text(&puffer)))
}

/// Rückgabe ungleich 0: abbrechen.
unsafe extern "C" fn fortschritt_c(p: c_int, kontext: *mut c_void) -> c_int {
    // SAFETY: Kontext ist der `Fortschritt` aus `installieren` (lebt während des Aufrufs).
    let f = unsafe { &mut *(kontext as *mut Fortschritt) };
    c_int::from(f(p.clamp(0, 100) as u32))
}

pub struct GitHub;

/// Q2: HTTPS-Abruf für Programme (Wetter-App), gleiche Zertifikatsprüfung
/// wie das Update; ohne WLAN-Verbindung sofort ein Fehler in Worten.
pub struct Https;

impl kern::abruf::Abrufer for Https {
    fn text(&self, url: &str) -> Result<(i32, String), String> {
        if !kern::wlan::zustand().verbunden {
            return Err(kern::sprache::t("No Wi-Fi connection", "Keine WLAN-Verbindung").into());
        }
        https_text(url, true)
    }
}

impl kern::aktualisierung::Quelle for GitHub {
    fn neueste(&self) -> Result<kern::aktualisierung::Freigabe, String> {
        if !kern::wlan::zustand().verbunden {
            return Err(kern::sprache::t("No Wi-Fi connection", "Keine WLAN-Verbindung").into());
        }
        let url = neueste_url()?;
        let (status, json) = https_text(&url, true)?;
        log::info!("UPDATE: Abfrage {url}: HTTP {status}, {} Byte", json.len());
        match status {
            200 => kern::aktualisierung::freigabe_fuer_board(&json, crate::board::DATEI_PRAEFIX, QUELLE.is_some()),
            404 => Err(kern::sprache::t("There is no update yet.", "Es gibt noch kein Update.").into()),
            s => Err(statusfehler(s)),
        }
    }

    fn installieren(&self, f: &kern::aktualisierung::Freigabe, fortschritt: Fortschritt) -> Result<(), String> {
        let (status, text) = https_text(&f.pruef_url, false)?;
        if status != 200 {
            log::warn!("UPDATE: Prüfsumme: HTTP {status}");
            return Err(ungeprueft());
        }
        let sha = kern::aktualisierung::sha256_aus_text(&text).ok_or_else(ungeprueft)?;
        log::info!("UPDATE: {} → {} (laufend {})", f.version, crate::slots::update_platz().to_string_lossy(), crate::slots::laufend());
        installieren_mit_sha(f, &sha, fortschritt)?;
        crate::slots::update_vormerken();
        log::info!("UPDATE: {} geschrieben und geprüft, Neustart in den neuen Platz", f.version);
        Ok(())
    }
}

/// D3 (App-Store): Programme mit eigenem Abbild (Doom, Quake) aus dem
/// neuesten Release: Datei genau nach Namen, SHA-256 aus `SHA256SUMS`, HTTPS
/// mit Zertifikatsprüfung; geschrieben wird ohne Startplatz-Wechsel.
pub struct GitHubAbbilder;

impl kern::aktualisierung::Abbilder for GitHubAbbilder {
    fn vorhanden(&self, platz: &str) -> Option<bool> {
        let c = CString::new(platz).ok()?;
        // SAFETY: gültige C-Zeichenkette; Flash-Zugriff im Schreib-Task (update.c).
        match unsafe { esp32os_bild_vorhanden(c.as_ptr(), core::ptr::null_mut()) } {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        }
    }

    fn fassung(&self, platz: &str) -> Option<String> {
        let c = CString::new(platz).ok()?;
        let mut f = [0u8; 16];
        // SAFETY: wie oben; schreibt genau 16 Byte.
        (unsafe { esp32os_bild_vorhanden(c.as_ptr(), f.as_mut_ptr().cast()) } == 1).then_some(())?;
        // (Abbilder von vor 1.4 haben dort irgendetwas)
        let text = f.strip_prefix(b"OS ").map(|t| t.split(|b| *b == 0).next().unwrap_or(t));
        Some(String::from_utf8_lossy(text.unwrap_or(b"")).into_owned())
    }

    fn installieren(&self, platz: &str, datei: &str, mut fortschritt: Fortschritt) -> Result<(), String> {
        if !kern::wlan::zustand().verbunden {
            return Err(kern::sprache::t("No Wi-Fi connection", "Keine WLAN-Verbindung").into());
        }
        // nur die Dateien dieses Boards (Guition: guition-doomapp.bin und
        // guition-SHA256SUMS)
        let (status, json) = https_text(&neueste_url()?, true)?;
        if status != 200 {
            return Err(statusfehler(status));
        }
        let http = QUELLE.is_some();
        let datei = format!("{}{datei}", crate::board::DATEI_PRAEFIX);
        let summen_name = format!("{}SHA256SUMS", crate::board::DATEI_PRAEFIX);
        let bild = kern::aktualisierung::datei_url_fuer(&json, &datei, http).ok_or_else(|| {
            log::warn!("APP-STORE: Release ohne {datei}");
            kern::sprache::t("Not available for this device yet.", "Für dieses Gerät noch nicht verfügbar.").to_string()
        })?;
        let summen_url = kern::aktualisierung::datei_url_fuer(&json, &summen_name, http).ok_or_else(ungeprueft)?;
        // während der Abfrage angetippt?
        if fortschritt(0) {
            return Err(abgebrochen());
        }
        let (status, summen) = https_text(&summen_url, false)?;
        if status != 200 {
            log::warn!("APP-STORE: {summen_name}: HTTP {status}");
            return Err(ungeprueft());
        }
        let sha = kern::aktualisierung::sha256_fuer(&summen, &datei).ok_or_else(ungeprueft)?;
        log::info!("APP-STORE: {datei} → {platz}");
        let (url, label) = (CString::new(bild).map_err(|_| fehlgeschlagen())?, CString::new(platz).map_err(|_| fehlgeschlagen())?);
        // SAFETY: Zeiger leben während des Aufrufs; Rückruf nur synchron.
        let r = unsafe { esp32os_bild_von_url(url.as_ptr(), label.as_ptr(), sha.as_ptr(), fortschritt_c, (&raw mut fortschritt).cast(), 0) };
        ota_fehler(r)?;
        log::info!("APP-STORE: {datei} installiert und geprüft");
        Ok(())
    }

    fn entfernen(&self, platz: &str) -> Result<(), String> {
        let c = CString::new(platz).map_err(|_| fehlgeschlagen())?;
        // SAFETY: gültige C-Zeichenkette; Flash-Zugriff im Schreib-Task.
        match unsafe { esp32os_bild_loeschen(c.as_ptr()) } {
            0 => {
                log::info!("APP-STORE: {platz} entfernt");
                Ok(())
            }
            e => {
                log::warn!("APP-STORE: {platz} nicht entfernt: {e}");
                Err(kern::sprache::t("Could not be removed. Try again.", "Liess sich nicht entfernen. Versuche es nochmals.").into())
            }
        }
    }
}

/// Faden mit Stapel im PSRAM starten (TLS braucht viel Stapel, der interne
/// RAM ist neben Anzeige und WLAN knapp – siehe W7).
pub fn psram_faden(name: &'static core::ffi::CStr, stapel: usize, f: impl FnOnce() + Send + 'static) -> bool {
    use esp_idf_svc::sys;
    // SAFETY: Konfiguration nur für das folgende pthread_create dieses Fadens.
    unsafe {
        let mut cfg = sys::esp_pthread_get_default_config();
        cfg.stack_size = stapel;
        cfg.stack_alloc_caps = sys::MALLOC_CAP_SPIRAM | sys::MALLOC_CAP_8BIT;
        cfg.thread_name = name.as_ptr();
        sys::esp_pthread_set_cfg(&cfg);
    }
    let ok = std::thread::Builder::new().stack_size(stapel).spawn(f).is_ok();
    // SAFETY: zurück auf die Vorgabe.
    unsafe {
        let d = sys::esp_pthread_get_default_config();
        sys::esp_pthread_set_cfg(&d);
    }
    ok
}

/// SHA-256 über mbedTLS (Selbsttest).
fn sha256(d: &[u8]) -> [u8; 32] {
    let mut aus = [0u8; 32];
    // SAFETY: Eingabe und Ausgabe passend gross.
    unsafe { esp_idf_svc::sys::mbedtls_sha256(d.as_ptr(), d.len(), aus.as_mut_ptr(), 0) };
    aus
}

/// Entwicklungs-Selbsttest (`ESP32OS_UPDATE_TEST=1`, nach der ersten
/// Verbindung): belegt HTTPS mit Zertifikatsprüfung zu GitHub, die Ablehnung
/// eines ungültigen Zertifikats und dass Prüfsumme und Abbildprüfung fremde
/// Daten nicht installieren (der Startplatz bleibt unverändert).
pub fn selbsttest() {
    log::info!("UPDATE-TEST: laufende Version {}, Platz {}, Ziel {}", desktop::shell::VERSION, crate::slots::laufend(), crate::slots::update_platz().to_string_lossy());
    // 1) Release-Abfrage über HTTPS (Zertifikat geprüft)
    match kern::aktualisierung::pruefen(desktop::shell::VERSION) {
        Ok(Some(f)) => log::info!("UPDATE-TEST: neuere Version {} gefunden", f.version),
        Ok(None) => log::info!("UPDATE-TEST: Version aktuell"),
        Err(e) => log::info!("UPDATE-TEST: Abfrage: {e}"),
    }
    // 2) Ungültiges Zertifikat muss scheitern
    match https_text("https://expired.badssl.com/", false) {
        Ok((s, _)) => log::error!("UPDATE-TEST: abgelaufenes Zertifikat ANGENOMMEN (HTTP {s}) – Fehler!"),
        Err(e) => log::info!("UPDATE-TEST: abgelaufenes Zertifikat abgelehnt wie verlangt ({e})"),
    }
    match https_text("https://self-signed.badssl.com/", false) {
        Ok((s, _)) => log::error!("UPDATE-TEST: selbst signiertes Zertifikat ANGENOMMEN (HTTP {s}) – Fehler!"),
        Err(e) => log::info!("UPDATE-TEST: selbst signiertes Zertifikat abgelehnt wie verlangt ({e})"),
    }
    // 3) Fremde Datei als „Abbild“: falsche Prüfsumme, dann richtige
    //    Prüfsumme, aber kein ESP32-Abbild → beides nicht installiert
    let url = "https://raw.githubusercontent.com/espressif/esp-idf/v5.5/README.md";
    let laufend_vorher = crate::slots::laufend();
    match https_text(url, false) {
        Ok((200, text)) => {
            let echt = sha256(text.as_bytes());
            let mut falsch = echt;
            falsch[0] ^= 0xFF;
            let mut ohne = |_p: u32| false;
            for (name, sha) in [("fremde Datei, falsche Prüfsumme", falsch), ("fremde Datei, richtige Prüfsumme", echt)] {
                let f = kern::aktualisierung::Freigabe { version: "test".into(), bild_url: url.into(), pruef_url: String::new() };
                let r = installieren_mit_sha(&f, &sha, &mut ohne);
                log::info!("UPDATE-TEST: {name}: {}", match r {
                    Ok(()) => "INSTALLIERT – Fehler!".to_string(),
                    Err(e) => format!("abgelehnt ({e})"),
                });
            }
            let name = boot_platz();
            log::info!("UPDATE-TEST: Startplatz danach {name} (läuft {laufend_vorher}) – {}", if name == laufend_vorher { "unverändert" } else { "GEÄNDERT – Fehler!" });
        }
        r => log::warn!("UPDATE-TEST: Testdatei nicht geladen: {:?}", r.map(|(s, _)| s)),
    }
}

/// OTA mit bekannter Prüfsumme (Kern von `installieren`).
fn installieren_mit_sha(f: &kern::aktualisierung::Freigabe, sha: &[u8; 32], mut fortschritt: Fortschritt) -> Result<(), String> {
    let ziel = crate::slots::update_platz();
    let url = CString::new(f.bild_url.as_str()).map_err(|_| fehlgeschlagen())?;
    // SAFETY: Zeiger leben während des Aufrufs; Rückruf nur synchron.
    let r = unsafe { esp32os_ota_von_url(url.as_ptr(), ziel.as_ptr(), sha.as_ptr(), fortschritt_c, (&raw mut fortschritt).cast()) };
    ota_fehler(r)
}

/// Ergebnis von `esp32os_ota_von_url`/`esp32os_bild_von_url` in Worten; die
/// Zahl steht nur im Log.
fn ota_fehler(r: c_int) -> Result<(), String> {
    use kern::sprache::t;
    if r == 0 {
        return Ok(());
    }
    log::warn!("UPDATE: nicht installiert: {r} (0x{r:x})");
    Err(match r {
        -5 => abgebrochen(),
        // Prüfsumme falsch
        -4 => t("Download damaged, not installed. Try again.", "Download beschädigt, nicht installiert. Versuche es nochmals.").into(),
        -3 => t("Download incomplete, not installed. Try again.", "Download unvollständig, nicht installiert. Versuche es nochmals.").into(),
        -2 => unterbrochen().into(),
        // Partition fehlt oder ist belegt, Speicher knapp
        -1 => t("No room right now. Restart the device and try again.", "Gerade kein Platz. Starte das Gerät neu und versuche es nochmals.").into(),
        // update.c: Board-Kennung im Abbild passt nicht (ESP_ERR_INVALID_VERSION)
        0x10A => t("This file is for another device and was not installed.", "Diese Datei ist für ein anderes Gerät, nicht installiert.").into(),
        _ => fehlgeschlagen(),
    })
}
