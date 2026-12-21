//! Z59: Nachrichten (RSS/Atom). Bis zu vier Feeds stehen oben als Reiter
//! (Schlüssel `rss` der Konfiguration, `Name=URL;…`; ohne Eintrag drei
//! Vorgaben). Ein Reiter lädt den Feed und zeigt die Meldungen (Titel,
//! Datum); ein Tipp zeigt die Meldung mit Text, „Im Browser“ öffnet den
//! Link. „+“ fügt einen Feed hinzu, ein Tipp auf den offenen Reiter lädt
//! neu oder entfernt ihn. Wischen oder die Pfeile blättern.
//!
//! Gelesen werden RSS 2.0 (`item`: title, link, description, pubDate) und
//! Atom (`entry`: title, link href, summary/content, updated) – ohne
//! XML-Bibliothek: CDATA, Entitäten und HTML im Text werden entfernt.

use kern::sprache::t;
use kern::sys;

pub const FX: i32 = 10;
pub const FY: i32 = 4;
pub const FW: i32 = 620;
pub const FH: i32 = 306;
pub const MAX_FEEDS: usize = 4;
const MAX_MELDUNGEN: usize = 60;
const K_REITER: u32 = 10;
pub const K_NEU: u32 = 20;
pub const K_HOCH: u32 = 21;
pub const K_RUNTER: u32 = 22;
pub const K_ZURUECK: u32 = 23;
pub const K_BROWSER: u32 = 24;
pub const K_MELDUNG: u32 = 30;
const LISTE_Y: i32 = 44;
const ZEILE_H: i32 = 38;
pub const ZEILEN: usize = 5;
const TEXT_H: i32 = 18;
/// Zeichen je Zeile (8 px breit) neben den Pfeilen.
const SPALTEN: usize = 68;

/// Vorgaben ohne gespeicherte Feeds.
pub const VORGABEN: [(&str, &str); 3] = [
    ("Tagesschau", "https://www.tagesschau.de/xml/rss2/"),
    ("SRF News", "https://www.srf.ch/news/bnf/rss/1646"),
    ("heise", "https://www.heise.de/rss/heise-atom.xml"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meldung {
    pub titel: String,
    pub link: String,
    pub text: String,
    pub datum: String,
}

// ------------------------------------------------------------ Lesen

/// Inhalt der Blöcke `<tag …>…</tag>` (Tagname genau, auch mit Präfix).
fn bloecke<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let mut v = Vec::new();
    let auf = format!("<{tag}");
    let zu = format!("</{tag}>");
    let mut rest = xml;
    while let Some(i) = rest.find(&auf) {
        let nach = &rest[i + auf.len()..];
        // genau dieser Tag (nicht <itemFoo)
        if !nach.starts_with(['>', ' ', '\n', '\r', '\t', '/']) {
            rest = nach;
            continue;
        }
        let Some(ende_kopf) = nach.find('>') else { break };
        if nach[..ende_kopf].ends_with('/') {
            v.push("");
            rest = &nach[ende_kopf + 1..];
            continue;
        }
        let inhalt = &nach[ende_kopf + 1..];
        let Some(e) = inhalt.find(&zu) else { break };
        v.push(&inhalt[..e]);
        rest = &inhalt[e + zu.len()..];
    }
    v
}

/// Erstes Feld `tag` im Block (roh).
fn feld<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    bloecke(block, tag).into_iter().next()
}

/// Kopf `<tag …>` (Attribute) aller Vorkommen.
fn koepfe<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let auf = format!("<{tag}");
    let mut v = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&auf) {
        let nach = &rest[i + auf.len()..];
        if nach.starts_with([' ', '\n', '\r', '\t']) {
            if let Some(e) = nach.find('>') {
                v.push(&nach[..e]);
            }
        }
        rest = nach;
    }
    v
}

fn attribut(kopf: &str, name: &str) -> Option<String> {
    for q in ['"', '\''] {
        let such = format!("{name}={q}");
        let mut rest = kopf;
        while let Some(i) = rest.find(&such) {
            // ganzes Wort (nicht data-href)
            let davor = rest[..i].chars().last();
            let wert = &rest[i + such.len()..];
            if davor.is_none_or(|c| c.is_whitespace()) {
                return wert.find(q).map(|e| entitaeten(&wert[..e]));
            }
            rest = wert;
        }
    }
    None
}

/// HTML-/XML-Entitäten auflösen.
pub fn entitaeten(s: &str) -> String {
    let mut aus = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        aus.push_str(&rest[..i]);
        let nach = &rest[i + 1..];
        let ende = nach.find(';').filter(|&e| e <= 10);
        let ersatz = ende.and_then(|e| {
            let n = &nach[..e];
            let c = match n {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                "auml" => Some('ä'),
                "ouml" => Some('ö'),
                "uuml" => Some('ü'),
                "Auml" => Some('Ä'),
                "Ouml" => Some('Ö'),
                "Uuml" => Some('Ü'),
                "szlig" => Some('ß'),
                "eacute" => Some('é'),
                "egrave" => Some('è'),
                "agrave" => Some('à'),
                "ndash" => Some('–'),
                "mdash" => Some('—'),
                "hellip" => Some('…'),
                "laquo" => Some('«'),
                "raquo" => Some('»'),
                "bdquo" => Some('„'),
                "ldquo" => Some('“'),
                "rdquo" => Some('”'),
                "lsquo" => Some('‘'),
                "rsquo" => Some('’'),
                "euro" => Some('€'),
                _ => n
                    .strip_prefix("#x")
                    .or_else(|| n.strip_prefix("#X"))
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            }?;
            Some((c, e))
        });
        match ersatz {
            Some((c, e)) => {
                aus.push(c);
                rest = &nach[e + 1..];
            }
            None => {
                aus.push('&');
                rest = nach;
            }
        }
    }
    aus.push_str(rest);
    aus
}

/// HTML-Tags entfernen. Review Z59: „<“ beginnt nur einen Tag, wenn ein
/// Buchstabe, „/“, „!“ oder „?“ folgt – „Preis < 5“ bleibt Text.
fn ohne_tags(s: &str) -> String {
    let mut aus = String::with_capacity(s.len());
    let mut im_tag = false;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '<' if !im_tag && it.peek().is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')) => {
                im_tag = true;
                aus.push(' ');
            }
            '>' if im_tag => im_tag = false,
            c if !im_tag => aus.push(c),
            _ => {}
        }
    }
    aus
}

/// Rohtext eines Felds lesbar machen: CDATA, Entitäten (auch doppelt
/// kodiertes HTML), Tags, Leerraum.
pub fn saeubern(s: &str) -> String {
    let s = s.replace("<![CDATA[", "").replace("]]>", "");
    let s = ohne_tags(&entitaeten(&ohne_tags(&s)));
    let s = ohne_tags(&entitaeten(&s));
    darstellbar(&s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Die Systemschrift kennt Unicode bis U+058A (Latein, Griechisch,
/// Kyrillisch): Gedankenstriche, typografische Anführungszeichen usw. als
/// ASCII, Unbekanntes (Emoji, …) als Leerzeichen statt Kästchen.
pub fn darstellbar(s: &str) -> String {
    let mut aus = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{2010}'..='\u{2015}' | '\u{2212}' => aus.push('-'),
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' | '\u{2039}' | '\u{203A}' => aus.push('\''),
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => aus.push('"'),
            '\u{2026}' => aus.push_str("..."),
            '\u{2022}' => aus.push('·'),
            '\u{20AC}' => aus.push_str("EUR"),
            c if (c as u32) < 0x58B => aus.push(c),
            _ => aus.push(' '),
        }
    }
    aus
}

const MONATE: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Datum kurz: „21.12.2026 10:15“ aus RFC 822 (RSS) oder ISO 8601 (Atom);
/// unbekannt: wie geliefert.
pub fn datum_kurz(s: &str) -> String {
    let s = s.trim();
    // ISO: 2026-12-21T10:15:00Z
    // Review Z59: nur reines ASCII schneiden (sonst Absturz mitten im Zeichen)
    if s.len() >= 16 && s.is_char_boundary(16) && s[..16].is_ascii() && s.as_bytes()[4] == b'-' && s.as_bytes()[10] == b'T' {
        return format!("{}.{}.{} {}", &s[8..10], &s[5..7], &s[..4], &s[11..16]);
    }
    // RFC 822: Sat, 21 Dec 2026 10:15:00 +0100
    let teile: Vec<&str> = s.split_once(',').map_or(s, |(_, r)| r).split_whitespace().collect();
    if let [tag, monat, jahr, zeit, ..] = teile.as_slice() {
        if let Some(m) = MONATE.iter().position(|n| monat.eq_ignore_ascii_case(n)) {
            let tag: u32 = tag.parse().unwrap_or(0);
            return format!("{tag:02}.{:02}.{jahr} {}", m + 1, zeit.get(..5).unwrap_or(zeit));
        }
    }
    s.to_string()
}

/// Feed lesen: (Titel des Feeds, Meldungen).
pub fn lesen(xml: &str) -> (String, Vec<Meldung>) {
    let atom = !xml.contains("<item") && xml.contains("<entry");
    let bl = bloecke(xml, if atom { "entry" } else { "item" });
    let kopf_ende = xml.find(if atom { "<entry" } else { "<item" }).unwrap_or(xml.len());
    let feed_titel = feld(&xml[..kopf_ende], "title").map(saeubern).unwrap_or_default();
    let meldungen = bl
        .into_iter()
        .take(MAX_MELDUNGEN)
        .map(|b| {
            let titel = feld(b, "title").map(saeubern).unwrap_or_default();
            let link = if atom {
                let k = koepfe(b, "link");
                let besser = k.iter().find(|k| attribut(k, "rel").is_none_or(|r| r == "alternate")).or(k.first());
                besser.and_then(|k| attribut(k, "href")).unwrap_or_default()
            } else {
                feld(b, "link").map(saeubern).unwrap_or_default()
            };
            let text = ["description", "summary", "content:encoded", "content"]
                .iter()
                .find_map(|f| feld(b, f).map(saeubern).filter(|s| !s.is_empty()))
                .unwrap_or_default();
            let datum = ["pubDate", "updated", "published", "dc:date"].iter().find_map(|f| feld(b, f)).map(|d| datum_kurz(&saeubern(d))).unwrap_or_default();
            Meldung { titel, link, text, datum }
        })
        .filter(|m| !m.titel.is_empty() || !m.text.is_empty())
        .collect();
    (feed_titel, meldungen)
}

/// Zeilen zu höchstens `breite` Zeichen (an Wortgrenzen, lange Wörter
/// werden geteilt).
pub fn umbrechen(s: &str, breite: usize) -> Vec<String> {
    let mut zeilen = Vec::new();
    let mut z = String::new();
    for wort in s.split_whitespace() {
        let mut wort: Vec<char> = wort.chars().collect();
        loop {
            let n = z.chars().count();
            let platz = if n == 0 { breite } else { breite.saturating_sub(n + 1) };
            if wort.len() <= platz {
                if n > 0 {
                    z.push(' ');
                }
                z.extend(wort.iter());
                break;
            }
            if n > 0 {
                zeilen.push(std::mem::take(&mut z));
                continue;
            }
            // Wort länger als eine Zeile
            zeilen.push(wort.drain(..breite).collect());
        }
    }
    if !z.is_empty() {
        zeilen.push(z);
    }
    zeilen
}

/// Feeds aus der Konfiguration (`Name=URL;…`), sonst die Vorgaben.
pub fn feeds_lesen(s: Option<&str>) -> Vec<(String, String)> {
    match s {
        None => VORGABEN.iter().map(|(n, u)| (n.to_string(), u.to_string())).collect(),
        Some(s) => s
            .split(';')
            .filter_map(|e| e.split_once('='))
            .map(|(n, u)| (n.trim().to_string(), u.trim().to_string()))
            .filter(|(n, u)| !n.is_empty() && (u.starts_with("https://") || u.starts_with("http://")))
            .take(MAX_FEEDS)
            .collect(),
    }
}

pub fn feeds_text(f: &[(String, String)]) -> String {
    f.iter().map(|(n, u)| format!("{}={}", n.replace([';', '='], " "), u.replace(';', "%3B"))).collect::<Vec<_>>().join(";")
}

/// Eingabe zu einer Adresse: ohne Schema „https://“ davor.
pub fn adresse(s: &str) -> String {
    let s = s.trim();
    if s.contains("://") { s.to_string() } else { format!("https://{s}") }
}

/// Name aus der Adresse (Rechnername ohne „www.“).
pub fn name_aus_url(u: &str) -> String {
    let rest = u.split_once("://").map_or(u, |(_, r)| r);
    let host = rest.split(['/', '?', ':']).next().unwrap_or(rest);
    host.trim_start_matches("www.").chars().take(14).collect()
}

// ------------------------------------------------------------ Anzeige

#[derive(Default)]
struct Zustand {
    feeds: Vec<(String, String)>,
    aktiv: usize,
    /// geladene Meldungen je Feed
    geladen: Vec<Option<Vec<Meldung>>>,
    oben: usize,
    /// offene Meldung (Index) und erste Textzeile
    offen: Option<usize>,
    text_oben: usize,
    meldung: Option<(String, u32)>,
}

static ZUSTAND: crate::Textmerker = crate::Textmerker::neu();
static MELDUNG: crate::Textmerker = crate::Textmerker::neu();

/// Für Tests: die angezeigte Meldung (Fehler, Hinweis).
pub fn meldung() -> String {
    MELDUNG.holen()
}

/// Für Tests: „Feed N, Meldungen M, offen O, oben X, Text T“.
pub fn zuletzt() -> String {
    ZUSTAND.holen()
}

fn text(x: i32, y: i32, s: &str, farbe: u32) {
    sys::text((x as u32) << 16 | y as u32 & 0xFFFF, 0x3000_0000 | farbe & 0xFF_FFFF, s.as_bytes(), s.chars().count() as u32, 0);
}

fn kuerzen(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut k: String = s.chars().take(n.saturating_sub(3)).collect();
        k.push_str("...");
        k
    }
}

/// „+“ steht hinter dem letzten Reiter (Anzahl der Feeds).
static NEU_NACH: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Lage (Arbeitsbereich) der Knöpfe.
pub fn knopf_lage(id: u32) -> (i32, i32, i32, i32) {
    match id {
        K_NEU => (4 + NEU_NACH.load(core::sync::atomic::Ordering::Relaxed) as i32 * 114, 4, 40, 34),
        K_ZURUECK => (4, 4, 110, 34),
        K_BROWSER => (118, 4, 160, 34),
        K_HOCH => (FW - 10 - 38, LISTE_Y, 34, 90),
        K_RUNTER => (FW - 10 - 38, LISTE_Y + 98, 34, 90),
        id if id >= K_MELDUNG => (4, LISTE_Y + (id - K_MELDUNG) as i32 * ZEILE_H, FW - 10 - 50, ZEILE_H - 2),
        id => (4 + (id - K_REITER) as i32 * 114, 4, 110, 34),
    }
}

/// Bildschirm-Mitte eines Knopfs (für Tests).
pub fn knopf_mitte(id: u32) -> (i32, i32) {
    let skin = kern::kern_abschnitt(|| kern::fenster::mit_welt(|w| w.skin.hoehe));
    let (x, y, w, h) = knopf_lage(id);
    (FX + 5 + x + w / 2, FY + skin + y + h / 2)
}

fn knopf(id: u32, farbe: u32, s: &str, tf: u32) {
    let (x, y, w, h) = knopf_lage(id);
    sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, farbe);
    let s = kuerzen(s, ((w - 8) / 8) as usize);
    text(x + (w - 8 * s.chars().count() as i32) / 2, y + (h - 16) / 2, &s, tf);
}

fn pfeile(z: &Zustand, hoch: bool, runter: bool) {
    let _ = z;
    for (id, an, oben) in [(K_HOCH, hoch, true), (K_RUNTER, runter, false)] {
        let (x, y, w, h) = knopf_lage(id);
        sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, id, if an { 0xD8DDE4 } else { 0xECEEF1 });
        let farbe = if an { 0x303A48 } else { 0xB0B6BE };
        let (mx, my) = (x + w / 2, y + h / 2);
        for i in 0..7 {
            let yy = if oben { my - 3 + i } else { my + 3 - i };
            sys::rechteck(((mx - i) as u32) << 16 | (2 * i + 1) as u32, (yy as u32) << 16 | 1, farbe);
        }
    }
}

fn meldungen(z: &Zustand) -> &[Meldung] {
    z.geladen.get(z.aktiv).and_then(|g| g.as_deref()).unwrap_or(&[])
}

fn text_zeilen(m: &Meldung) -> (Vec<String>, Vec<String>) {
    (umbrechen(&m.titel, SPALTEN).into_iter().take(3).collect(), umbrechen(&m.text, SPALTEN))
}

/// Höhe des Arbeitsbereichs (Fenster ohne Titelleiste und Rand).
fn innen_h() -> i32 {
    FH - sys::stil(4, 0, 0, &mut []).0 as i32 - 5
}

/// Sichtbare Textzeilen einer Meldung (unten bleibt Platz für eine Meldung).
fn text_sichtbar(titel: usize) -> usize {
    let frei = innen_h() - 20 - (LISTE_Y + titel as i32 * TEXT_H + TEXT_H + 10);
    (frei / TEXT_H).max(1) as usize
}

fn zeichnen(z: &Zustand) {
    sys::neuzeichnen(1);
    sys::fenster((FX as u32) << 16 | (FW - 1) as u32, (FY as u32) << 16 | (FH - 1) as u32, 0x33 << 24 | 0xF4F5F7, 0, Some(t("News (RSS)", "Nachrichten (RSS)")));
    let liste = meldungen(z);
    match z.offen.and_then(|i| liste.get(i)) {
        Some(m) => {
            knopf(K_ZURUECK, 0xD8DDE4, t("< Back", "< Zurück"), 0x202020);
            if !m.link.is_empty() {
                knopf(K_BROWSER, 0x3A7BD5, t("Open in browser", "Im Browser"), 0xFFFFFF);
            }
            let (titel, zeilen) = text_zeilen(m);
            let mut y = LISTE_Y;
            for l in &titel {
                text(8, y, l, 0x1A3F75);
                y += TEXT_H;
            }
            text(8, y, &m.datum, 0x707A88);
            y += TEXT_H + 10;
            let n = text_sichtbar(titel.len());
            if zeilen.is_empty() {
                text(8, y, t("(no text - open in the browser)", "(kein Text - im Browser öffnen)"), 0x707A88);
            }
            for l in zeilen.iter().skip(z.text_oben).take(n) {
                text(8, y, l, 0x181818);
                y += TEXT_H;
            }
            pfeile(z, z.text_oben > 0, z.text_oben + n < zeilen.len());
        }
        None => {
            for (i, (n, _)) in z.feeds.iter().enumerate() {
                let an = i == z.aktiv;
                knopf(K_REITER + i as u32, if an { 0x3A7BD5 } else { 0xD8DDE4 }, n, if an { 0xFFFFFF } else { 0x202020 });
            }
            NEU_NACH.store(z.feeds.len() as u32, core::sync::atomic::Ordering::Relaxed);
            if z.feeds.len() < MAX_FEEDS {
                knopf(K_NEU, 0x2E9E6F, "+", 0xFFFFFF);
            }
            if z.feeds.is_empty() {
                text(10, LISTE_Y + 10, t("No feeds. Add one with +.", "Keine Feeds. Mit + hinzufügen."), 0x505050);
            }
            for (k, m) in liste.iter().skip(z.oben).take(ZEILEN).enumerate() {
                let (x, y, w, h) = knopf_lage(K_MELDUNG + k as u32);
                let grund = if k % 2 == 0 { 0xFFFFFF } else { 0xF0F2F5 };
                sys::knopf((x as u32) << 16 | (w - 1) as u32, (y as u32) << 16 | (h - 1) as u32, K_MELDUNG + k as u32, grund);
                text(x + 6, y + 2, &kuerzen(&m.titel, ((w - 12) / 8) as usize), 0x101010);
                text(x + 6, y + 19, &kuerzen(&m.datum, 30), 0x707A88);
            }
            pfeile(z, z.oben > 0, z.oben + ZEILEN < liste.len());
        }
    }
    if let Some((m, f)) = &z.meldung {
        // leere Liste: oben in der Liste, sonst am unteren Rand
        let y = if z.offen.is_none() && liste.is_empty() { LISTE_Y + 10 } else { innen_h() - 18 };
        text(10, y, &kuerzen(m, 70), *f);
    }
    MELDUNG.setzen(z.meldung.as_ref().map_or("", |(m, _)| m.as_str()));
    ZUSTAND.setzen(&format!("Feed {}, Meldungen {}, offen {:?}, oben {}, Text {}", z.aktiv, liste.len(), z.offen, z.oben, z.text_oben));
    sys::neuzeichnen(2);
}

fn laden(z: &mut Zustand) {
    let Some((name, url)) = z.feeds.get(z.aktiv).cloned() else { return };
    z.meldung = Some((t("Loading ...", "Lade ...").into(), 0x505050));
    zeichnen(z);
    let ergebnis = match kern::abruf::text(&url) {
        Ok((200, s)) => {
            let (_, m) = lesen(&s);
            if m.is_empty() { Err(t("No news found in this feed", "Keine Meldungen im Feed gefunden").to_string()) } else { Ok(m) }
        }
        Ok((st, _)) => Err(format!("{} (HTTP {st})", t("Feed not available", "Feed nicht erreichbar"))),
        // ohne WLAN: sagen, wo man es einschaltet
        Err(_) if !kern::wlan::zustand().verbunden => Err(t("No Wi-Fi - connect in Settings > Wi-Fi", "Kein WLAN - in Einstellungen > WLAN verbinden").into()),
        Err(e) => Err(format!("{} {e}", t("Could not load:", "Laden fehlgeschlagen:"))),
    };
    sys::debug_text(&format!("RSS: {name} – {:?}", ergebnis.as_ref().map(Vec::len)));
    z.geladen.resize(z.feeds.len(), None);
    match ergebnis {
        Ok(m) => {
            z.geladen[z.aktiv] = Some(m);
            z.meldung = None;
        }
        Err(e) => z.meldung = Some((e, 0xB03030)),
    }
    z.oben = 0;
}

fn speichern(z: &Zustand) {
    crate::konfig::rss_setzen(&feeds_text(&z.feeds));
}

fn neu(z: &mut Zustand) {
    // ohne „https://“ getippt (auf der Bildschirmtastatur mühsam): ergänzen
    let Some(url) = crate::dateimanager::name_dialog(t("Feed address (e.g. example.org/feed)", "Feed-Adresse (z. B. beispiel.ch/feed)"), "") else { return };
    let url = adresse(&url);
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() < 12 || url.contains(' ') {
        z.meldung = Some((t("Invalid address", "Ungültige Adresse").into(), 0xB03030));
        return;
    }
    let vorgabe = name_aus_url(&url);
    // Abbrechen heisst: keinen Feed hinzufügen
    let Some(name) = crate::dateimanager::name_dialog(t("Name of the feed", "Name des Feeds"), &vorgabe) else { return };
    z.feeds.push((name.replace([';', '='], " "), url));
    z.geladen.push(None);
    z.aktiv = z.feeds.len() - 1;
    speichern(z);
    laden(z);
}

/// Programm „rss“.
pub fn programm() {
    let feeds = feeds_lesen(crate::konfig::rss().as_deref());
    let mut z = Zustand { geladen: vec![None; feeds.len()], feeds, ..Default::default() };
    sys::maske(0x27);
    zeichnen(&z);
    if !z.feeds.is_empty() {
        laden(&mut z);
        zeichnen(&z);
    }
    loop {
        match sys::warte_ereignis() {
            1 => zeichnen(&z),
            2 => {
                let k = sys::taste();
                // Escape: aus der Meldung zurück
                if k & 0xFF != 1 && (k >> 8 & 0xFF) == 27 && z.offen.take().is_some() {
                    zeichnen(&z);
                }
            }
            3 => {
                let id = sys::knopf_id() >> 8;
                match id {
                    1 => return,
                    K_NEU => neu(&mut z),
                    K_ZURUECK => z.offen = None,
                    K_BROWSER => {
                        if let Some(m) = z.offen.and_then(|i| meldungen(&z).get(i)) {
                            sys::debug_text(&format!("RSS: Browser {}", m.link));
                            if crate::anwendungen().iter().any(|a| a.programm == "browser") {
                                let _ = kern::datei::starten("/sys/browser", &m.link);
                            } else {
                                z.meldung = Some((t("No browser on this device", "Kein Browser auf diesem Gerät").into(), 0xB03030));
                            }
                        }
                    }
                    K_HOCH | K_RUNTER => blaettern(&mut z, if id == K_HOCH { -1 } else { 1 }),
                    id if (K_MELDUNG..K_MELDUNG + ZEILEN as u32).contains(&id) => {
                        let i = z.oben + (id - K_MELDUNG) as usize;
                        if i < meldungen(&z).len() {
                            z.offen = Some(i);
                            z.text_oben = 0;
                        }
                    }
                    id if (K_REITER..K_REITER + MAX_FEEDS as u32).contains(&id) && ((id - K_REITER) as usize) < z.feeds.len() => {
                        let i = (id - K_REITER) as usize;
                        if i == z.aktiv {
                            // offener Reiter: neu laden oder entfernen
                            let (x, y) = knopf_mitte(id);
                            match kolibri::dialog::kontextmenue(x, y, &[t("Reload", "Neu laden"), t("Remove feed", "Feed entfernen"), t("Cancel", "Abbrechen")]) {
                                Some(0) => laden(&mut z),
                                Some(1) => {
                                    let (n, _) = z.feeds.remove(i);
                                    z.geladen.remove(i);
                                    z.aktiv = z.aktiv.min(z.feeds.len().saturating_sub(1));
                                    z.oben = 0;
                                    speichern(&z);
                                    z.meldung = Some((format!("{} {n}", t("Removed:", "Entfernt:")), 0x505050));
                                    if z.geladen.get(z.aktiv).is_some_and(Option::is_none) {
                                        laden(&mut z);
                                    }
                                }
                                _ => {}
                            }
                        } else {
                            z.aktiv = i;
                            z.oben = 0;
                            z.meldung = None;
                            if z.geladen[i].is_none() {
                                laden(&mut z);
                            }
                        }
                    }
                    _ => {}
                }
                zeichnen(&z);
            }
            6 => {
                let s = sys::maus(7) as i16 as i32;
                if s != 0 {
                    blaettern(&mut z, s.signum());
                    zeichnen(&z);
                }
            }
            _ => {}
        }
    }
}

fn blaettern(z: &mut Zustand, richtung: i32) {
    let liste = meldungen(z);
    match z.offen.and_then(|i| liste.get(i)) {
        Some(m) => {
            let (titel, zeilen) = text_zeilen(m);
            let n = text_sichtbar(titel.len());
            let max = zeilen.len().saturating_sub(n);
            z.text_oben = (z.text_oben as i32 + richtung * (n as i32 - 1).max(1)).clamp(0, max as i32) as usize;
        }
        None => {
            let max = liste.len().saturating_sub(ZEILEN);
            z.oben = (z.oben as i32 + richtung * (ZEILEN as i32 - 1)).clamp(0, max as i32) as usize;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/"><channel>
<title>Beispiel &amp; Co</title><link>https://example.org/</link>
<item><title><![CDATA[Erste Meldung: Ä & Ö]]></title><link>https://example.org/1</link>
<description>&lt;p&gt;Ein &lt;b&gt;fetter&lt;/b&gt; Text &amp;amp; mehr&lt;/p&gt;</description>
<pubDate>Mon, 21 Dec 2026 09:05:00 +0100</pubDate></item>
<item><title>Zweite</title><link>https://example.org/2</link><content:encoded><![CDATA[<p>Nur <i>Inhalt</i> &#8211; mit &#x263A;</p>]]></content:encoded></item>
<itemFoo>kein Eintrag</itemFoo>
</channel></rss>"#;

    const ATOM: &str = r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom"><title type="text">heise</title>
<entry><title>Atom-Meldung</title><link rel="enclosure" href="https://x/bild.jpg"/><link rel="alternate" type="text/html" href="https://example.org/a?x=1&amp;y=2"/>
<summary type="html">Kurz &lt;em&gt;gefasst&lt;/em&gt;</summary><updated>2026-12-21T10:15:00+01:00</updated></entry></feed>"#;

    #[test]
    fn rss_und_atom() {
        let (titel, m) = lesen(RSS);
        assert_eq!(titel, "Beispiel & Co");
        assert_eq!(m.len(), 2);
        assert_eq!(m[0], Meldung { titel: "Erste Meldung: Ä & Ö".into(), link: "https://example.org/1".into(), text: "Ein fetter Text & mehr".into(), datum: "21.12.2026 09:05".into() });
        assert_eq!(m[1].text, "Nur Inhalt - mit");
        assert_eq!(saeubern("„Zitat“ – 5 € … ‘x’ 🙂 Ωж"), "\"Zitat\" - 5 EUR ... 'x' Ωж");
        assert_eq!(m[1].datum, "");
        let (titel, m) = lesen(ATOM);
        assert_eq!(titel, "heise");
        assert_eq!(m, vec![Meldung { titel: "Atom-Meldung".into(), link: "https://example.org/a?x=1&y=2".into(), text: "Kurz gefasst".into(), datum: "21.12.2026 10:15".into() }]);
        assert_eq!(lesen("kein xml").1, vec![]);
    }

    #[test]
    fn umbruch_feeds_namen() {
        assert_eq!(umbrechen("eins zwei drei vier", 9), vec!["eins zwei", "drei vier"]);
        assert_eq!(umbrechen("abcdefghijkl x", 5), vec!["abcde", "fghij", "kl x"]);
        assert!(umbrechen("", 5).is_empty());
        assert_eq!(feeds_lesen(None).len(), 3);
        assert_eq!(feeds_lesen(Some("")), vec![]);
        let f = vec![("A;B".to_string(), "https://a.b/x;y".to_string()), ("C".into(), "http://c".into())];
        assert_eq!(feeds_lesen(Some(&feeds_text(&f))), vec![("A B".into(), "https://a.b/x%3By".into()), ("C".into(), "http://c".into())]);
        assert_eq!(feeds_lesen(Some("x=ftp://a;y=https://b")), vec![("y".into(), "https://b".into())]);
        assert_eq!(name_aus_url("https://www.heise.de/rss/x.xml"), "heise.de");
        assert_eq!(adresse(" heise.de/rss "), "https://heise.de/rss");
        assert_eq!(adresse("http://a.b/c"), "http://a.b/c");
        assert_eq!(datum_kurz("Tue, 1 Dec 2026 23:59:59 GMT"), "01.12.2026 23:59");
        assert_eq!(datum_kurz("gestern"), "gestern");
        // Review Z59: kein Absturz bei Nicht-ASCII
        assert_eq!(datum_kurz("2026-1é21T10:15"), "2026-1é21T10:15");
        assert_eq!(datum_kurz("2026-12-21T10:1é"), "2026-12-21T10:1é");
        assert_eq!(saeubern("Inflation &lt; 2 Prozent"), "Inflation < 2 Prozent");
        assert_eq!(saeubern("<![CDATA[Preis < 5 <b>EUR</b>]]>"), "Preis < 5 EUR");
    }
}
