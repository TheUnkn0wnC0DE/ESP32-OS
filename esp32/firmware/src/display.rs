//! Portrait display on MIPI-DSI (2 lanes), video mode; for the panel see
//! [`crate::board`].
//!
//! Der DSI-Controller liest das Bild selbstständig aus einem Bildspeicher im
//! PSRAM (Waveshare 66-mal, Guition 60-mal pro Sekunde; der
//! Zähler [`refreshes`] misst den echten Wert). Drei Bildspeicher im Wechsel:
//!
//! * [`Display::acquire`] liefert den ältesten, sobald das Display ihn nicht
//!   mehr ausliest – dorthin schreibt der PPA das neue Bild (streifenweise).
//! * [`Display::present`] schaltet um; wirksam wird das mit dem nächsten
//!   Bildanfang (VSync) – kein Zerreissen. Damit ist die Bildrate auch auf die
//!   Bildwiederholrate des Panels begrenzt.

use crate::board::*;
#[cfg(not(feature = "waveshare-lcd-x"))]
use crate::hw::zeroed;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use esp_idf_svc::sys::{self, EspError, esp};

pub const FB_COUNT: usize = 3;
pub const FB_BYTES: usize = LCD_W * LCD_H * 2;

/// Fertig ausgelesene Bilder seit dem Start (Interrupt „refresh done“).
static REFRESHES: AtomicU32 = AtomicU32::new(0);
/// Zeit des letzten Bildwechsels (µs, die unteren 32 Bit).
static BILD_UM: AtomicU32 = AtomicU32::new(0);

#[cfg(not(feature = "waveshare-lcd-x"))]
unsafe extern "C" {
    /// Quelle des Pixeltakts: 480 MHz / Teiler (komponenten/esp32os/dsi_takt.c).
    fn esp32os_dsi_takt(teiler: u32) -> u32;
}

/// Zähler der Bildwechsel des Panels (zum Messen der Wiederholrate).
pub fn refreshes() -> u32 {
    REFRESHES.load(Ordering::Acquire)
}

/// Task, die auf den nächsten Bildwechsel wartet (sonst null).
static WARTET: AtomicPtr<sys::tskTaskControlBlock> = AtomicPtr::new(core::ptr::null_mut());

unsafe extern "C" fn on_refresh_done(
    _panel: sys::esp_lcd_panel_handle_t,
    _edata: *mut sys::esp_lcd_dpi_panel_event_data_t,
    _ctx: *mut c_void,
) -> bool {
    // SAFETY: liest nur die Uhr, auch aus einem Interrupt.
    BILD_UM.store(unsafe { sys::esp_timer_get_time() } as u32, Ordering::Relaxed);
    REFRESHES.fetch_add(1, Ordering::Release);
    // Wartende Task sofort wecken (statt 1-ms-Abfrage).
    let t = WARTET.swap(core::ptr::null_mut(), Ordering::AcqRel);
    let mut geweckt: sys::BaseType_t = 0;
    if !t.is_null() {
        // SAFETY: gültiger Task-Handle (die Task wartet gerade); aus der ISR.
        unsafe { sys::vTaskGenericNotifyGiveFromISR(t, 0, &mut geweckt) };
    }
    geweckt != 0
}

/// Wer auf den Bildwechsel wartet, soll gleich nachsehen (siehe
/// [`Display::bildwechsel_abwarten_oder`]).
pub fn wecken() {
    let t = WARTET.swap(core::ptr::null_mut(), Ordering::AcqRel);
    if !t.is_null() {
        // SAFETY: gültiger Task-Handle; steht nur da, solange die Task wartet
        // oder gleich danach noch einmal nachsieht, und sie endet nie.
        unsafe { sys::xTaskGenericNotify(t, 0, 0, sys::eNotifyAction_eIncrement, core::ptr::null_mut()) };
    }
}

/// Wartet, bis `fertig()` gilt – geweckt vom Bildwechsel-Interrupt.
fn warte_auf_bildwechsel(fertig: impl Fn() -> bool) {
    while !fertig() {
        // SAFETY: eigener Task-Handle; die Benachrichtigung zählt, auch wenn
        // der Interrupt zwischen Eintragen und Warten kommt. Höchstens 2 ms
        // warten (Sicherheitsnetz, falls ein Interrupt verloren ginge).
        unsafe {
            WARTET.store(sys::xTaskGetCurrentTaskHandle(), Ordering::Release);
            if fertig() {
                WARTET.store(core::ptr::null_mut(), Ordering::Release);
                break;
            }
            sys::ulTaskGenericNotifyTake(0, 1, 2);
        }
    }
}

/// Die Bildspeicher der Anzeige; sie liegen fest, sobald es `panel` gibt.
fn bildspeicher(panel: sys::esp_lcd_panel_handle_t) -> Result<[*mut u16; FB_COUNT], EspError> {
    let mut fb: [*mut c_void; FB_COUNT] = [core::ptr::null_mut(); FB_COUNT];
    // SAFETY: gültiges Panel mit FB_COUNT Bildspeichern, je ein Platz dafür.
    esp!(unsafe {
        sys::esp_lcd_dpi_panel_get_frame_buffer(
            panel,
            FB_COUNT as u32,
            &mut fb[0] as *mut *mut c_void,
            &mut fb[1] as *mut *mut c_void,
            &mut fb[2] as *mut *mut c_void,
        )
    })?;
    Ok(fb.map(|p| p.cast()))
}

/// Bildspeicher mit einer Farbe füllen, bis in den PSRAM.
///
/// # Safety
/// `p` ist einer aus [`bildspeicher`], und niemand sonst schreibt darin.
unsafe fn fuellen(p: *mut u16, farbe: u16) -> Result<(), EspError> {
    // SAFETY: siehe oben; so gross ist jeder.
    unsafe {
        core::slice::from_raw_parts_mut(p, LCD_W * LCD_H).fill(farbe);
        esp!(sys::esp_cache_msync(p.cast(), FB_BYTES, crate::hw::CACHE_MSYNC_DIR_C2M as _))
    }
}

pub struct Display {
    panel: sys::esp_lcd_panel_handle_t,
    /// DBI-Befehlskanal (DCS-Befehle wie Sleep-In, die der HX8394-Treiber
    /// nicht anbietet).
    io: sys::esp_lcd_panel_io_handle_t,
    fbs: [*mut u16; FB_COUNT],
    /// Angezeigter (bzw. ab dem nächsten Bild angezeigter) Bildspeicher.
    shown: usize,
    /// Bildspeicher, in den gerade geschrieben wird.
    target: usize,
    /// `REFRESHES` beim letzten und vorletzten Umschalten.
    last_switch: u32,
    prev_switch: u32,
    brightness: u8,
}

impl Display {
    pub fn new(fill: u16) -> Result<Self, EspError> {
        Self::mit_takt(fill, false)
    }

    /// `spiel`: der Pixeltakt für Spiele, die jeden Bildwechsel treffen
    /// sollen (`DPI_SPIEL` in `board`: Teiler des Pixeltakts, Pause nach der
    /// Zeile).
    pub fn mit_takt(fill: u16, #[cfg_attr(feature = "waveshare-lcd-x", expect(unused_variables, reason = "fester Takt des Herstellers"))] spiel: bool) -> Result<Self, EspError> {
        // SAFETY: Reihenfolge und Werte wie im Board-Support-Paket von
        // Waveshare; Konfigurationen leben bis zum Ende der Aufrufe, Handles
        // bis zum Programmende.
        unsafe {
            #[cfg(feature = "waveshare-lcd-x")]
            let (panel, io) = {
                const _: () = assert!(sys::CONFIG_BSP_LCD_DPI_BUFFER_NUMS == FB_COUNT as u32);
                const _: () = assert!(sys::CONFIG_BSP_LCD_COLOR_FORMAT_RGB565 == 1);
                const _: () = assert!(sys::CONFIG_BSP_DISPLAY_BRIGHTNESS_LEDC_CH == 1);
                let mut panel = core::ptr::null_mut();
                let mut io = core::ptr::null_mut();
                esp!(sys::bsp_display_new(core::ptr::null(), &mut panel, &mut io))?;
                (panel, io)
            };
            #[cfg(not(feature = "waveshare-lcd-x"))]
            let (panel, io) = {
                // 1) Versorgung der MIPI-D-PHY (LDO-Kanal 3, 2,5 V).
                let mut ldo_cfg: sys::esp_ldo_channel_config_t = zeroed();
                ldo_cfg.chan_id = DSI_PHY_LDO_CHAN;
                ldo_cfg.voltage_mv = DSI_PHY_LDO_MV;
                let mut ldo = core::ptr::null_mut();
                esp!(sys::esp_ldo_acquire_channel(&ldo_cfg, &mut ldo))?;

                // 2) DSI-Bus und Befehlskanal (DBI) für die Initialisierung.
                let mut bus_cfg: sys::esp_lcd_dsi_bus_config_t = zeroed();
                bus_cfg.bus_id = 0;
                bus_cfg.num_data_lanes = DSI_LANES;
                bus_cfg.lane_bit_rate_mbps = DSI_LANE_MBPS as _; // ESP-IDF 5.5: f32
                let mut bus = core::ptr::null_mut();
                esp!(sys::esp_lcd_new_dsi_bus(&bus_cfg, &mut bus))?;
                let mut io_cfg: sys::esp_lcd_dbi_io_config_t = zeroed();
                io_cfg.virtual_channel = 0;
                io_cfg.lcd_cmd_bits = 8;
                io_cfg.lcd_param_bits = 8;
                let mut io = core::ptr::null_mut();
                esp!(sys::esp_lcd_new_panel_io_dbi(bus, &io_cfg, &mut io))?;

                // 3) Videotakt und Bildspeicher (DPI), RGB565, drei Puffer.
                let mut dpi: sys::esp_lcd_dpi_panel_config_t = zeroed();
                dpi.virtual_channel = 0;
                dpi.dpi_clk_src = sys::soc_periph_mipi_dsi_dpi_clk_src_t_MIPI_DSI_DPI_CLK_SRC_DEFAULT;
                dpi.dpi_clock_freq_mhz = DPI_CLOCK_MHZ as _;
                let spiel = DPI_SPIEL.filter(|_| spiel);
                if let Some((t, _)) = spiel {
                    dpi.dpi_clock_freq_mhz = 480.0 / t as f32;
                    esp32os_dsi_takt(t);
                } else if let Some(t) = DPI_PLL_TEILER {
                    esp32os_dsi_takt(t);
                }
                dpi.pixel_format = sys::lcd_color_rgb_pixel_format_t_LCD_COLOR_PIXEL_FORMAT_RGB565;
                dpi.num_fbs = FB_COUNT as u8;
                dpi.video_timing.h_size = LCD_W as u32;
                dpi.video_timing.v_size = LCD_H as u32;
                dpi.video_timing.hsync_pulse_width = HSYNC_PULSE;
                dpi.video_timing.hsync_back_porch = HSYNC_BACK;
                dpi.video_timing.hsync_front_porch = spiel.map_or(HSYNC_FRONT, |s| s.1);
                dpi.video_timing.vsync_pulse_width = VSYNC_PULSE;
                dpi.video_timing.vsync_back_porch = VSYNC_BACK;
                dpi.video_timing.vsync_front_porch = VSYNC_FRONT;

                // 4) Panel driver (sends the init sequence).
                let panel = create_panel(bus, io, &dpi)?;
                // Dabei wartet er fast nur (0,3 s): solange füllt der andere
                // Kern die Bildspeicher (5,5 MB, danach wären es 0,1 s mehr).
                // Gelesen werden sie erst ab `init`, das Licht ist noch aus.
                let adressen = bildspeicher(panel)?.map(|p| p as usize);
                let fuellt = crate::hw::spawn_pinned(c"fuellen", 1, 3, 4096, move || {
                    let t0 = crate::hw::now_us();
                    adressen.iter().try_for_each(|&p| fuellen(p as *mut u16, fill)).expect("Bildspeicher");
                    log::info!("Panel: Bildspeicher gefüllt in {} ms", (crate::hw::now_us() - t0) / 1000);
                });
                esp!(sys::esp_lcd_panel_reset(panel))?;
                esp!(sys::esp_lcd_panel_init(panel))?;
                // Nicht jeder Treiber kennt An/Aus – ein Fehler hier ist egal.
                let _ = sys::esp_lcd_panel_disp_on_off(panel, true);
                fuellt.join().expect("Bildspeicher");
                (panel, io)
            };

            // 5) Bildspeicher mit der Hintergrundfarbe
            let fbs = bildspeicher(panel)?;
            #[cfg(feature = "waveshare-lcd-x")]
            fbs.iter().try_for_each(|&p| fuellen(p, fill))?;
            // ESP-IDF 5.5: `on_refresh_done` ist veraltet und teilt sich eine
            // Union mit dem Nachfolger `on_frame_buf_complete` (gleiche
            // Bedeutung: Bildspeicher wird nicht mehr gelesen).
            let cbs = sys::esp_lcd_dpi_panel_event_callbacks_t {
                on_color_trans_done: None,
                __bindgen_anon_1: sys::esp_lcd_dpi_panel_event_callbacks_t__bindgen_ty_1 {
                    on_frame_buf_complete: Some(on_refresh_done),
                },
                on_vsync: None,
            };
            esp!(sys::esp_lcd_dpi_panel_register_event_callbacks(panel, &cbs, core::ptr::null_mut()))?;

            let d = Self { panel, io, fbs, shown: 0, target: 0, last_switch: 0, prev_switch: 0, brightness: 0 };
            #[cfg(not(feature = "waveshare-lcd-x"))]
            let d = {
                let mut d = d;
                d.backlight_init()?;
                d
            };
            Ok(d)
        }
    }

    /// Register des Panels lesen (DCS), z. B. 0x05 Fehlerzähler der
    /// DSI-Strecke, 0x0A Betriebszustand, 0x45 aktuelle Zeile.
    pub fn lesen<const N: usize>(&self, cmd: i32) -> Result<[u8; N], i32> {
        let mut b = [0u8; N];
        // SAFETY: gültiger DBI-Kanal aus `new`; der Puffer hat N Byte.
        match unsafe { sys::esp_lcd_panel_io_rx_param(self.io, cmd, b.as_mut_ptr().cast(), N) } {
            0 => Ok(b),
            e => Err(e),
        }
    }

    /// Hintergrundlicht per PWM (LEDC, 5 kHz, 10 Bit, Timer 1, Kanal 1) –
    /// wie im Board-Support-Paket.
    #[cfg(not(feature = "waveshare-lcd-x"))]
    fn backlight_init(&mut self) -> Result<(), EspError> {
        let mut timer: sys::ledc_timer_config_t = zeroed();
        timer.speed_mode = sys::ledc_mode_t_LEDC_LOW_SPEED_MODE;
        timer.duty_resolution = sys::ledc_timer_bit_t_LEDC_TIMER_10_BIT;
        timer.timer_num = sys::ledc_timer_t_LEDC_TIMER_1;
        timer.freq_hz = 5000;
        let mut ch: sys::ledc_channel_config_t = zeroed();
        ch.gpio_num = LCD_BACKLIGHT;
        ch.speed_mode = sys::ledc_mode_t_LEDC_LOW_SPEED_MODE;
        ch.channel = sys::ledc_channel_t_LEDC_CHANNEL_1;
        ch.timer_sel = sys::ledc_timer_t_LEDC_TIMER_1;
        ch.duty = 0;
        #[cfg(feature = "waveshare-43")]
        ch.flags.set_output_invert(1);
        // SAFETY: gültige Konfigurationen.
        unsafe {
            esp!(sys::ledc_timer_config(&timer))?;
            esp!(sys::ledc_channel_config(&ch))?;
        }
        Ok(())
    }

    /// Helligkeit 1..=10 (quadratisch, damit die Stufen gleichmässig wirken).
    /// Helligkeit 1..=10; 0 = Hintergrundlicht aus (Bildschirmschoner).
    pub fn set_brightness(&mut self, level: u8) {
        let level = level.min(10);
        if level == self.brightness {
            return;
        }
        self.brightness = level;
        let duty = if level == 0 { 0 } else { (1023 * level as u32 * level as u32 / 100).max(40) };
        // SAFETY: Kanal wurde in `backlight_init` eingerichtet.
        unsafe {
            sys::ledc_set_duty(sys::ledc_mode_t_LEDC_LOW_SPEED_MODE, sys::ledc_channel_t_LEDC_CHANNEL_1, duty);
            sys::ledc_update_duty(sys::ledc_mode_t_LEDC_LOW_SPEED_MODE, sys::ledc_channel_t_LEDC_CHANNEL_1);
        }
    }

    /// Nächster Bildspeicher zum Beschreiben. Wartet, bis das Display ihn
    /// nicht mehr ausliest: Er war bis zum vorletzten Umschalten zu sehen und
    /// ist frei, sobald danach ein Bild fertig ausgelesen wurde.
    /// Panel schlafen legen (DCS Display-Off 0x28 + Sleep-In 0x10) bzw.
    /// wecken (Sleep-Out 0x11, 120 ms laut HX8394-Datenblatt, Display-On
    /// 0x29). Der HX8394-Treiber kennt `disp_sleep` nicht (0x106), daher
    /// direkt über den DBI-Kanal. Ergebnis: ESP-Fehlercodes (0 = ok).
    pub fn schlafen(&mut self, an: bool) -> (i32, i32) {
        // SAFETY: gültiger DBI-Kanal aus `new`, Befehle ohne Parameter.
        unsafe {
            let dcs = |c: i32| sys::esp_lcd_panel_io_tx_param(self.io, c, core::ptr::null(), 0);
            if an {
                let a = dcs(0x28);
                std::thread::sleep(std::time::Duration::from_millis(20));
                let b = dcs(0x10);
                (a, b)
            } else {
                let b = dcs(0x11);
                std::thread::sleep(std::time::Duration::from_millis(120));
                let a = dcs(0x29);
                (a, b)
            }
        }
    }

    pub fn acquire(&mut self) -> *mut u16 {
        self.target = (self.shown + 1) % FB_COUNT;
        let prev = self.prev_switch;
        warte_auf_bildwechsel(|| refreshes().wrapping_sub(prev) != 0);
        self.fbs[self.target]
    }

    /// Wartet, bis das vorige Bild `n` Bildwechsel lang dran war; liefert die
    /// Wartezeit in µs. Auch bei `n` = 1: Früher umzuschalten hiesse, dass
    /// manche Bilder nie zu sehen sind – die Bewegung springt dann, und das
    /// Spiel rechnet mehr Bilder, als das Display zeigt.
    pub fn abwarten(&self, n: u32) -> u32 {
        let t0 = crate::hw::now_us();
        let last = self.last_switch;
        warte_auf_bildwechsel(|| refreshes().wrapping_sub(last) >= n.max(1));
        (crate::hw::now_us() - t0) as u32
    }

    /// Zeigt den mit [`Display::acquire`] geholten Bildspeicher ab dem
    /// nächsten Bildanfang an, aber frühestens `n` Bildwechsel nach dem
    /// vorigen Bild. Liefert den Bildwechsel-Zähler, ab dem er zu sehen ist
    /// (für gleichmässigen Spieltakt, siehe `FramePacer`).
    pub fn present_nach(&mut self, n: u32) -> u32 {
        self.abwarten(n);
        self.present()
    }

    /// H5: Wartet, bis ein Bildspeicher frei ist, und liefert seine Nummer
    /// und den Zeiger. `gleich`: erst, wenn das vorige Bild zu sehen ist –
    /// so beginnt die Arbeit kurz nach dem Bildwechsel, mit der neuesten
    /// Berührung, und das Bild ist beim nächsten Wechsel zu sehen. Sonst
    /// schon vorher (dritter Bildspeicher, wenn die Arbeit länger dauert).
    pub fn frei(&mut self, gleich: bool) -> (usize, *mut u16) {
        let ab = if gleich { self.last_switch } else { self.prev_switch };
        warte_auf_bildwechsel(|| refreshes().wrapping_sub(ab) != 0);
        self.target = (self.shown + 1) % FB_COUNT;
        (self.target, self.fbs[self.target])
    }

    /// H5: Um wie viele µs ein Bild, das jetzt beginnt, dem Takt voraus ist:
    /// Wartet das vorige noch auf seinen Bildwechsel, ist es erst einen
    /// später dran.
    pub fn voraus(&self, periode_us: u32) -> u32 {
        if refreshes() != self.last_switch {
            return 0;
        }
        periode_us.saturating_sub((crate::hw::now_us() as u32).wrapping_sub(BILD_UM.load(Ordering::Relaxed)))
    }

    /// H5: Den Bildspeicher aus [`Display::frei`] zeigen. Die 2D-DMA hat ihn
    /// geschrieben, im Cache steht nichts davon: Eine Zeile Abgleich genügt
    /// zum Umschalten (das ganze Bild kostete bis zu 1 ms).
    pub fn zeigen(&mut self) -> u32 {
        let last = self.last_switch;
        // das vorige Bild kommt auf jeden Fall dran
        warte_auf_bildwechsel(|| refreshes().wrapping_sub(last) != 0);
        self.umschalten(1)
    }

    /// Bis zum nächsten Bildwechsel warten.
    pub fn bildwechsel_abwarten(&self) {
        let ab = refreshes();
        warte_auf_bildwechsel(|| refreshes() != ab);
    }

    /// Dasselbe, aber nur, solange `eher` nicht gilt.
    pub fn bildwechsel_abwarten_oder(&self, eher: impl Fn() -> bool) {
        let ab = refreshes();
        warte_auf_bildwechsel(|| refreshes() != ab || eher());
    }

    /// K362: Welchen Bildspeicher liest die Anzeige in diesem Augenblick? Nicht
    /// aus der eigenen Buchführung, sondern aus der Quelladresse der DMA, die
    /// das Panel versorgt. None: gerade keinen (zwischen zwei Bildern).
    pub fn wird_gelesen(&self) -> Option<usize> {
        const SAR0: usize = 0x5008_1100;
        (0..4).find_map(|kanal| {
            // SAFETY: liest nur ein Register (Kanal 1 bis 4 der DW-GDMA).
            let q = unsafe { core::ptr::read_volatile((SAR0 + kanal * 0x100) as *const u32) } as usize;
            self.fbs.iter().position(|&fb| (fb as usize..fb as usize + FB_BYTES).contains(&q))
        })
    }

    /// H5: Ist das letzte Bild zu sehen und nichts unterwegs? Dann der
    /// gezeigte Bildspeicher und die beiden freien, der nächste zuerst.
    pub fn ruhig(&self) -> Option<[(usize, *mut u16); FB_COUNT]> {
        (refreshes().wrapping_sub(self.last_switch) != 0).then(|| core::array::from_fn(|i| (self.shown + i) % FB_COUNT).map(|i| (i, self.fbs[i])))
    }

    /// Der gerade angezeigte Bildspeicher (für Bildschirmfotos).
    pub fn gezeigt(&self) -> *const u16 {
        self.fbs[self.shown]
    }

    /// … und seine Nummer.
    pub fn gezeigt_nr(&self) -> usize {
        self.shown
    }

    pub fn present(&mut self) -> u32 {
        self.umschalten(LCD_H as i32)
    }

    /// Dasselbe, wenn im Cache nichts mehr von diesem Bild steht: Eine Zeile
    /// Abgleich genügt wie bei [`Display::zeigen`].
    pub fn present_sauber(&mut self) -> u32 {
        self.umschalten(1)
    }

    fn umschalten(&mut self, zeilen: i32) -> u32 {
        // SAFETY: Der Zeiger ist ein Bildspeicher des Treibers → er schaltet
        // nur um (kein Kopieren, nur Cache-Abgleich).
        unsafe {
            sys::esp_lcd_panel_draw_bitmap(
                self.panel,
                0,
                0,
                LCD_W as i32,
                zeilen,
                self.fbs[self.target] as *const c_void,
            );
        }
        self.shown = self.target;
        self.prev_switch = self.last_switch;
        self.last_switch = refreshes();
        // Umgeschaltet wird am Ende des laufenden Bildes.
        self.last_switch.wrapping_add(1)
    }
}
