//! Z55: Desktop frei anordnen (wie bei Android).
//!
//! Der Desktop ist ein Raster aus [`SPALTEN`] × [`ZEILEN`] Zellen. Ein
//! Programm-Symbol belegt eine Zelle, ein Widget zwei nebeneinander. Im
//! Modus „Anordnen“ zieht man Symbole und Widgets mit dem Finger in eine
//! andere Zelle; Symbole, die dort lagen, rücken in die nächsten freien
//! Zellen nach. Die Lage wird in der Konfiguration gespeichert
//! (Schlüssel `layout`, z. B. `info@0,0;w:uhr@4,0`).
//!
//! Ohne gespeicherte Anordnung und ohne Widgets bleibt der Desktop wie
//! früher (5 × 3 Zellen à 108 × 84, siehe `shell::raster`).

use crate::widgets::Kachel;

pub const SPALTEN: i32 = 6;
pub const ZEILEN: i32 = 4;
/// Zellgrösse und Rand (640 × 360 logisch, Taskleiste ab 312: 4 + 4 · 76 = 308).
pub const ZW: i32 = 104;
pub const ZH: i32 = 76;
pub const X0: i32 = 8;
pub const Y0: i32 = 4;

/// Oberkante des Rasters im jetzigen Stil (KolibriOS: 8, wie früher).
fn oben() -> i32 {
    if kern::thema::oldschool() { 8 } else { Y0 }
}

/// Ein Teil des Desktops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Teil {
    App(&'static str),
    Widget(Kachel),
}

impl Teil {
    /// Breite in Zellen (Widgets 2, Symbole 1).
    pub fn breite(self) -> i32 {
        match self {
            Teil::App(_) => 1,
            Teil::Widget(_) => 2,
        }
    }

    pub fn schluessel(self) -> String {
        match self {
            Teil::App(p) => p.to_string(),
            Teil::Widget(k) => format!("w:{}", widget_name(k)),
        }
    }
}

fn widget_name(k: Kachel) -> &'static str {
    match k {
        Kachel::Uhr => "clock",
        Kachel::Wetter => "weather",
        Kachel::Akku => "battery",
        Kachel::Wecker => "alarm",
        Kachel::Termin => "appointment",
    }
}

/// Platz eines Teils (Spalte, Zeile der linken Zelle).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anordnung {
    pub teile: Vec<(Teil, i32, i32)>,
}

/// Gespeicherte Lage lesen: `schluessel@spalte,zeile;…`.
pub fn lesen(s: &str) -> Vec<(String, i32, i32)> {
    s.split(';')
        .filter_map(|e| {
            // Programmnamen dürfen selbst „@“ enthalten (@spiel_doom)
            let (k, p) = e.trim().rsplit_once('@')?;
            let (c, r) = p.split_once(',')?;
            Some((k.to_string(), c.trim().parse().ok()?, r.trim().parse().ok()?))
        })
        .collect()
}

impl Anordnung {
    /// Text für die Konfiguration.
    pub fn text(&self) -> String {
        self.teile.iter().map(|(t, c, r)| format!("{}@{c},{r}", t.schluessel())).collect::<Vec<_>>().join(";")
    }

    fn belegt(&self, c: i32, r: i32, ohne: Option<usize>) -> Option<usize> {
        self.teile.iter().enumerate().find(|(i, (t, tc, tr))| Some(*i) != ohne && *tr == r && c >= *tc && c < tc + t.breite()).map(|(i, _)| i)
    }

    fn passt(&self, t: Teil, c: i32, r: i32, ohne: Option<usize>) -> bool {
        c >= 0 && r >= 0 && c + t.breite() <= SPALTEN && r < ZEILEN && (c..c + t.breite()).all(|x| self.belegt(x, r, ohne).is_none())
    }

    /// Erste freie Lage für `t`, spaltenweise von links oben (wie früher die
    /// Symbole).
    fn frei(&self, t: Teil) -> Option<(i32, i32)> {
        (0..SPALTEN).flat_map(|c| (0..ZEILEN).map(move |r| (c, r))).find(|&(c, r)| self.passt(t, c, r, None))
    }

    /// Anordnung aus den Programmen und sichtbaren Widgets: gespeicherte
    /// Lagen zuerst (wenn gültig und frei), Widgets sonst rechts
    /// untereinander, Symbole in die freien Zellen. Passt nicht alles,
    /// fallen Widgets weg (von hinten) – Symbole nie.
    pub fn berechnen(apps: &[&'static str], widgets: &[Kachel], gespeichert: &[(String, i32, i32)]) -> Anordnung {
        let mut widgets = widgets.to_vec();
        loop {
            let a = Self::versuch(apps, &widgets, gespeichert);
            if a.teile.iter().filter(|t| matches!(t.0, Teil::App(_))).count() == apps.len() || widgets.is_empty() {
                return a;
            }
            widgets.pop();
        }
    }

    fn versuch(apps: &[&'static str], widgets: &[Kachel], gespeichert: &[(String, i32, i32)]) -> Anordnung {
        let mut a = Anordnung { teile: Vec::new() };
        let alle: Vec<Teil> = widgets.iter().map(|&k| Teil::Widget(k)).chain(apps.iter().map(|&p| Teil::App(p))).collect();
        let mut offen = Vec::new();
        for t in &alle {
            match gespeichert.iter().find(|g| g.0 == t.schluessel()) {
                Some(&(_, c, r)) if a.passt(*t, c, r, None) => a.teile.push((*t, c, r)),
                _ => offen.push(*t),
            }
        }
        // Widgets ohne gespeicherte Lage: rechts untereinander (wie früher)
        let mut zeile = 0;
        for t in offen.iter().filter(|t| matches!(t, Teil::Widget(_))) {
            while zeile < ZEILEN && !a.passt(*t, SPALTEN - 2, zeile, None) {
                zeile += 1;
            }
            let lage = if zeile < ZEILEN { Some((SPALTEN - 2, zeile)) } else { a.frei(*t) };
            if let Some((c, r)) = lage {
                a.teile.push((*t, c, r));
            }
        }
        for t in offen.iter().filter(|t| matches!(t, Teil::App(_))) {
            if let Some((c, r)) = a.frei(*t) {
                a.teile.push((*t, c, r));
            }
        }
        a
    }

    /// Teil `i` nach (`c`, `r`) ziehen. Symbole dort rücken in die nächsten
    /// freien Zellen; auf ein anderes Widget oder über den Rand: `false`.
    pub fn verschieben(&mut self, i: usize, c: i32, r: i32) -> bool {
        let Some(&(t, ac, ar)) = self.teile.get(i) else { return false };
        if (ac, ar) == (c, r) {
            return true;
        }
        if c < 0 || r < 0 || c + t.breite() > SPALTEN || r >= ZEILEN {
            return false;
        }
        // was liegt im Ziel?
        let mut weg: Vec<usize> = (c..c + t.breite()).filter_map(|x| self.belegt(x, r, Some(i))).collect();
        weg.sort_unstable();
        weg.dedup();
        if weg.iter().any(|&j| matches!(self.teile[j].0, Teil::Widget(_))) {
            return false;
        }
        let verdraengt: Vec<Teil> = weg.iter().map(|&j| self.teile[j].0).collect();
        // verdrängte Symbole heraus, dann das gezogene Teil ans Ziel
        let gezogen = self.teile[i].0;
        self.teile = self.teile.iter().enumerate().filter(|(j, _)| !weg.contains(j) && *j != i).map(|(_, t)| *t).collect();
        self.teile.push((gezogen, c, r));
        // Einzelnes Symbol auf ein Symbol: die beiden tauschen (die alte
        // Zelle ist frei); sonst in die nächsten freien Zellen
        if verdraengt.len() == 1 && t.breite() == 1 && self.passt(verdraengt[0], ac, ar, None) {
            self.teile.push((verdraengt[0], ac, ar));
        } else {
            for v in verdraengt {
                if let Some((fc, fr)) = self.frei(v) {
                    self.teile.push((v, fc, fr));
                }
            }
        }
        true
    }

    /// Teil unter der Zelle (`c`, `r`).
    pub fn bei(&self, c: i32, r: i32) -> Option<usize> {
        self.belegt(c, r, None)
    }
}

/// Zelle unter dem Bildschirmpunkt (`x`, `y`), auch ausserhalb geklemmt.
pub fn zelle(x: i32, y: i32) -> (i32, i32) {
    (((x - X0).div_euclid(ZW)).clamp(0, SPALTEN - 1), ((y - oben()).div_euclid(ZH)).clamp(0, ZEILEN - 1))
}

/// Rechteck (x, y, w, h) eines Teils in Zelle (`c`, `r`).
pub fn rechteck(t: Teil, c: i32, r: i32) -> (i32, i32, i32, i32) {
    (X0 + c * ZW, oben() + r * ZH, t.breite() * ZW, ZH)
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPS: [&str; 7] = ["info", "dateimanager", "einstellungen", "notizen", "rechner", "uhr", "@spiel_doom"];

    #[test]
    fn standard_wie_frueher_widgets_rechts() {
        let a = Anordnung::berechnen(&APPS, &[Kachel::Uhr, Kachel::Wetter], &[]);
        assert!(a.teile.contains(&(Teil::Widget(Kachel::Uhr), 4, 0)));
        assert!(a.teile.contains(&(Teil::Widget(Kachel::Wetter), 4, 1)));
        // Symbole spaltenweise
        assert!(a.teile.contains(&(Teil::App("info"), 0, 0)));
        assert!(a.teile.contains(&(Teil::App("rechner"), 1, 0)));
        assert!(a.teile.contains(&(Teil::App("@spiel_doom"), 1, 2)));
        assert_eq!(lesen("@spiel_doom@3,1;w:clock@0,2"), vec![("@spiel_doom".to_string(), 3, 1), ("w:clock".to_string(), 0, 2)]);
        // Text hin und zurück
        let b = Anordnung::berechnen(&APPS, &[Kachel::Uhr, Kachel::Wetter], &lesen(&a.text()));
        assert_eq!(a.teile.len(), b.teile.len());
        for t in &a.teile {
            assert!(b.teile.contains(t), "{t:?}");
        }
    }

    #[test]
    fn verschieben_symbole_ruecken_nach() {
        let mut a = Anordnung::berechnen(&APPS, &[Kachel::Uhr], &[]);
        let i = a.teile.iter().position(|t| t.0 == Teil::App("uhr")).unwrap();
        // auf „info“ (0,0): die beiden tauschen
        let alt = (a.teile[i].1, a.teile[i].2);
        assert!(a.verschieben(i, 0, 0));
        assert!(a.teile.contains(&(Teil::App("uhr"), 0, 0)));
        assert!(a.teile.contains(&(Teil::App("info"), alt.0, alt.1)));
        // Widget auf zwei Symbole: beide rücken in freie Zellen
        let w = a.teile.iter().position(|t| t.0 == Teil::Widget(Kachel::Uhr)).unwrap();
        assert!(a.verschieben(w, 0, 1));
        assert!(a.teile.contains(&(Teil::Widget(Kachel::Uhr), 0, 1)));
        assert_eq!(a.teile.len(), APPS.len() + 1, "nichts verloren");
        for c in 0..SPALTEN {
            for r in 0..ZEILEN {
                let n = a.teile.iter().filter(|(t, tc, tr)| *tr == r && c >= *tc && c < tc + t.breite()).count();
                assert!(n <= 1, "Zelle {c},{r} doppelt");
            }
        }
        // über den Rand oder auf ein Widget: nein
        let s = a.teile.iter().position(|t| t.0 == Teil::App("notizen")).unwrap();
        assert!(!a.verschieben(s, 1, 1), "auf das Widget");
        let w = a.teile.iter().position(|t| t.0 == Teil::Widget(Kachel::Uhr)).unwrap();
        assert!(!a.verschieben(w, 5, 0), "Widget ragt über den Rand");
    }

    #[test]
    fn zu_viele_widgets_fallen_weg_symbole_nie() {
        let apps: Vec<&'static str> = (0..20).map(|i| ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t"][i]).collect();
        let a = Anordnung::berechnen(&apps, &crate::widgets::ALLE, &[]);
        assert_eq!(a.teile.iter().filter(|t| matches!(t.0, Teil::App(_))).count(), 20);
        assert_eq!(a.teile.iter().filter(|t| matches!(t.0, Teil::Widget(_))).count(), 2);
        assert_eq!(zelle(8 + 104 * 2 + 5, 8 + 76 + 3), (2, 1));
        assert_eq!(zelle(-50, 900), (0, 3));
    }
}
