//! Zweisprachigkeit (Deutsch/Englisch).
//! Die aktive Sprache liegt global, damit alle Fenster ohne Durchreichen übersetzen können.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Sprache {
    /// Deutsch, wenn Windows auf Deutsch steht, sonst Englisch
    #[default]
    Auto,
    De,
    En,
}

/// Reihenfolge der Einträge in der Auswahlliste
const ALLE: [Sprache; 3] = [Sprache::Auto, Sprache::De, Sprache::En];

impl Sprache {
    /// Kürzel für die Einstellungsdatei
    pub fn kuerzel(self) -> &'static str {
        match self {
            Sprache::Auto => "auto",
            Sprache::De => "de",
            Sprache::En => "en",
        }
    }

    pub fn aus_kuerzel(s: &str) -> Sprache {
        ALLE.into_iter().find(|x| x.kuerzel() == s).unwrap_or_default()
    }

    pub fn index(self) -> usize {
        ALLE.iter().position(|x| *x == self).unwrap_or(0)
    }

    pub fn aus_index(i: usize) -> Sprache {
        ALLE.get(i).copied().unwrap_or_default()
    }
}

static ENGLISCH: AtomicBool = AtomicBool::new(false);

fn system_ist_deutsch() -> bool {
    const LANG_GERMAN: u16 = 0x07; // untere 10 Bit der LANGID = Hauptsprache
    unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() & 0x3FF == LANG_GERMAN }
}

/// Aktive Sprache setzen.
pub fn setzen(s: Sprache) {
    let en = match s {
        Sprache::De => false,
        Sprache::En => true,
        Sprache::Auto => !system_ist_deutsch(),
    };
    ENGLISCH.store(en, Ordering::Relaxed);
}

/// Ist gerade Englisch aktiv?
pub fn en() -> bool {
    ENGLISCH.load(Ordering::Relaxed)
}

/// Text in der aktiven Sprache.
pub fn t(de: &'static str, en_text: &'static str) -> &'static str {
    if en() {
        en_text
    } else {
        de
    }
}
