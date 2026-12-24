//! Auto-Shutdown – Tray-Programm für Windows.
//!
//! Zur eingestellten Uhrzeit erscheint ein Countdown-Fenster. Wird es nicht
//! rechtzeitig mit „PC anlassen“ bestätigt, fährt der PC herunter.

#![windows_subsystem = "windows"]

mod sprache;

use chrono::{Datelike, Duration, Local, NaiveDateTime, NaiveTime, Timelike};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

use sprache::{en, t, Sprache};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------------------
// Konstanten
// ---------------------------------------------------------------------------
const TITEL: &str = "Auto-Shutdown";
const KLASSE_HAUPT: &str = "AreadoxAutoShutdownHaupt";
const KLASSE_EINST: &str = "AreadoxAutoShutdownEinstellungen";
const KLASSE_COUNTDOWN: &str = "AreadoxAutoShutdownCountdown";
const MUTEX_NAME: &str = "Local\\AreadoxAutoShutdown";

const RUN_SCHLUESSEL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "AutoShutdown";

const WM_TRAY: u32 = WM_APP + 1;
const WM_ZEIGEN: u32 = WM_APP + 2;
const TIMER_PRUEFEN: usize = 1;
const TIMER_COUNTDOWN: usize = 2;

/// Wenn der PC zum geplanten Zeitpunkt im Standby war: so lange danach wird
/// noch gefragt, später wird die Abfrage übersprungen.
const KULANZ_MINUTEN: i64 = 5;
const TEST_SEKUNDEN: u32 = 15;

// Steuerelement-IDs
const ID_OK: i32 = 1; // = IDOK  (Enter)
const ID_ABBRECHEN: i32 = 2; // = IDCANCEL (Esc)
const ID_ZEIT: i32 = 101;
const ID_VORWARN: i32 = 102;
const ID_WIEDERHOLEN: i32 = 103;
const ID_AKTIV: i32 = 104;
const ID_ERZWINGEN: i32 = 105;
const ID_AUTOSTART: i32 = 106;
const ID_STATUS: i32 = 107;
const ID_SPRACHE: i32 = 108;
const ID_CD_TEXT: i32 = 201;
const ID_CD_BALKEN: i32 = 202;
const ID_ANLASSEN: i32 = 203;
const ID_JETZT: i32 = 204;
const ID_NICHT_MEHR: i32 = 205;

// Menü-IDs
const M_AKTIV: usize = 1001;
const M_AUSSETZEN: usize = 1002;
const M_TEST: usize = 1003;
const M_EINST: usize = 1004;
const M_BEENDEN: usize = 1005;
const M_WDH_BEENDEN: usize = 1006;

const DC_HASDEFID_WERT: isize = 0x534B;
const PBM_SETSTATE_MSG: u32 = WM_USER + 16;
const PBST_NORMAL_WERT: usize = 1;
const PBST_ERROR_WERT: usize = 2;

/// „HH:mm“ für das Uhrzeit-Feld (statisch, damit der Zeiger gültig bleibt)
static ZEITFORMAT: [u16; 6] = [b'H' as u16, b'H' as u16, b':' as u16, b'm' as u16, b'm' as u16, 0];

static DPI: AtomicU32 = AtomicU32::new(96);
static MSG_TASKBAR_NEU: AtomicU32 = AtomicU32::new(0);

// ---------------------------------------------------------------------------
// Einstellungen (Datei: %APPDATA%\AutoShutdown\einstellungen.ini)
// ---------------------------------------------------------------------------
#[derive(Clone)]
struct Config {
    stunde: u32,
    minute: u32,
    vorwarnung: u32,
    wiederholen: u32,
    aktiv: bool,
    erzwingen: bool,
    sprache: Sprache,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            stunde: 23,
            minute: 0,
            vorwarnung: 120,
            wiederholen: 30,
            aktiv: true,
            erzwingen: false,
            sprache: Sprache::Auto,
        }
    }
}

fn config_pfad() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("AutoShutdown").join("einstellungen.ini"))
}

impl Config {
    fn laden() -> Config {
        let mut c = Config::default();
        let Some(inhalt) = config_pfad().and_then(|p| std::fs::read_to_string(p).ok()) else {
            return c;
        };
        for zeile in inhalt.lines() {
            let Some((k, v)) = zeile.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "zeit" => {
                    if let Ok(t) = NaiveTime::parse_from_str(v, "%H:%M") {
                        c.stunde = t.hour();
                        c.minute = t.minute();
                    }
                }
                "vorwarnung" => c.vorwarnung = v.parse().unwrap_or(c.vorwarnung).clamp(10, 3600),
                "wiederholen" => c.wiederholen = v.parse().unwrap_or(c.wiederholen).min(720),
                "aktiv" => c.aktiv = v == "1",
                "erzwingen" => c.erzwingen = v == "1",
                "sprache" => c.sprache = Sprache::aus_kuerzel(v),
                _ => {}
            }
        }
        c
    }

    fn speichern(&self) -> std::io::Result<()> {
        let pfad = config_pfad().ok_or_else(|| std::io::Error::other(t("APPDATA nicht gefunden", "APPDATA not found")))?;
        if let Some(ordner) = pfad.parent() {
            std::fs::create_dir_all(ordner)?;
        }
        let b = |x: bool| if x { "1" } else { "0" };
        std::fs::write(
            pfad,
            format!(
                "zeit={:02}:{:02}\nvorwarnung={}\nwiederholen={}\naktiv={}\nerzwingen={}\nsprache={}\n",
                self.stunde,
                self.minute,
                self.vorwarnung,
                self.wiederholen,
                b(self.aktiv),
                b(self.erzwingen),
                self.sprache.kuerzel()
            ),
        )
    }
}

// ---------------------------------------------------------------------------
// Programmzustand
// ---------------------------------------------------------------------------
struct App {
    cfg: Config,
    naechste: Option<NaiveDateTime>,
    /// true, wenn die nächste Abfrage eine Wiederholung nach „PC anlassen“ ist
    wiederholung: bool,
    haupt: HWND,
    einst: HWND,
    countdown: HWND,
    rest: u32,
    gesamt: u32,
    test: bool,
    font: HFONT,
    font_gross: HFONT,
    icon_klein: HICON,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Kurzer Zugriff auf den Zustand. Innerhalb der Closure keine Fensterfunktionen
/// aufrufen, die Nachrichten an eigene Fenster schicken.
fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(a.borrow_mut().as_mut().expect("App nicht initialisiert")))
}

// ---------------------------------------------------------------------------
// Hilfsfunktionen
// ---------------------------------------------------------------------------
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn px(v: i32) -> i32 {
    v * DPI.load(Ordering::Relaxed) as i32 / 96
}

fn loword(v: usize) -> i32 {
    (v & 0xFFFF) as i32
}

fn kopiere(ziel: &mut [u16], text: &str) {
    let max = ziel.len() - 1;
    let mut n = 0;
    for (i, c) in text.encode_utf16().take(max).enumerate() {
        ziel[i] = c;
        n = i + 1;
    }
    ziel[n] = 0;
}

unsafe fn text_setzen(h: HWND, s: &str) {
    let v = w(s);
    SetWindowTextW(h, v.as_ptr());
}

unsafe fn text_lesen(h: HWND) -> String {
    let len = GetWindowTextLengthW(h);
    let mut buf = vec![0u16; len as usize + 1];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), len + 1);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

unsafe fn meldung(eltern: HWND, text: &str, icon: u32) {
    let (t, c) = (w(text), w(TITEL));
    MessageBoxW(eltern, t.as_ptr(), c.as_ptr(), MB_OK | icon | MB_TOPMOST | MB_SETFOREGROUND);
}

fn jetzt() -> NaiveDateTime {
    Local::now().naive_local()
}

/// Nächster Termin zur eingestellten Uhrzeit, der nach `t` liegt.
fn naechster_nach(cfg: &Config, t: NaiveDateTime) -> Option<NaiveDateTime> {
    if !cfg.aktiv {
        return None;
    }
    let zeit = NaiveTime::from_hms_opt(cfg.stunde, cfg.minute, 0)?;
    let kandidat = t.date().and_time(zeit);
    Some(if kandidat > t { kandidat } else { kandidat + Duration::days(1) })
}

fn zeit_text(termin: NaiveDateTime) -> String {
    let heute = jetzt().date();
    let uhr = format!("{:02}:{:02}", termin.hour(), termin.minute());
    if termin.date() == heute {
        format!("{} {uhr}", t("heute", "today"))
    } else if Some(termin.date()) == heute.succ_opt() {
        format!("{} {uhr}", t("morgen", "tomorrow"))
    } else {
        const TAGE: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
        const TAGE_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        let tag = termin.weekday().num_days_from_monday() as usize;
        if en() {
            format!("{} {:02}/{:02} {uhr}", TAGE_EN[tag], termin.day(), termin.month())
        } else {
            format!("{} {:02}.{:02}. {uhr}", TAGE[tag], termin.day(), termin.month())
        }
    }
}

fn status_text(naechste: Option<NaiveDateTime>, aktiv: bool, wiederholung: bool) -> String {
    let titel = t("Nächste Abfrage", "Next prompt");
    match naechste {
        Some(n) if wiederholung => format!("{titel}: {} ({})", zeit_text(n), t("Wiederholung", "repeat")),
        Some(n) => format!("{titel}: {}", zeit_text(n)),
        None if aktiv => t("Abfrage läuft gerade", "Prompt is showing").to_string(),
        None => t("Abfrage ist deaktiviert", "Prompt is disabled").to_string(),
    }
}

// ---------------------------------------------------------------------------
// Autostart (HKCU\...\Run)
// ---------------------------------------------------------------------------
fn autostart_aktiv() -> bool {
    let (k, n) = (w(RUN_SCHLUESSEL), w(RUN_NAME));
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut())
            == ERROR_SUCCESS
    }
}

fn autostart_setzen(an: bool) -> bool {
    let (k, n) = (w(RUN_SCHLUESSEL), w(RUN_NAME));
    unsafe {
        if an {
            let Ok(exe) = std::env::current_exe() else { return false };
            let wert = w(&format!("\"{}\" --autostart", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                k.as_ptr(),
                n.as_ptr(),
                REG_SZ,
                wert.as_ptr() as *const c_void,
                (wert.len() * 2) as u32,
            ) == ERROR_SUCCESS
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr());
            r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND
        }
    }
}

// ---------------------------------------------------------------------------
// Tray-Symbol
// ---------------------------------------------------------------------------
unsafe fn tray(aktion: NOTIFY_ICON_MESSAGE, info: Option<(&str, &str)>) {
    let (hwnd, icon, naechste, aktiv, wdh) = app(|a| (a.haupt, a.icon_klein, a.naechste, a.cfg.aktiv, a.wiederholung));
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = icon;
    kopiere(&mut nid.szTip, &format!("{TITEL}\n{}", status_text(naechste, aktiv, wdh)));
    if let Some((titel, text)) = info {
        nid.uFlags |= NIF_INFO;
        kopiere(&mut nid.szInfoTitle, titel);
        kopiere(&mut nid.szInfo, text);
        nid.dwInfoFlags = NIIF_INFO;
    }
    Shell_NotifyIconW(aktion, &nid);
}

/// Zeigt den aktuellen Plan im Tray-Tooltip und im Einstellungsfenster an.
unsafe fn anzeige_aktualisieren() {
    tray(NIM_MODIFY, None);
    let (einst, naechste, aktiv, wdh) = app(|a| (a.einst, a.naechste, a.cfg.aktiv, a.wiederholung));
    if !einst.is_null() {
        text_setzen(GetDlgItem(einst, ID_STATUS), &status_text(naechste, aktiv, wdh));
    }
}

unsafe fn neu_planen() {
    app(|a| {
        a.naechste = naechster_nach(&a.cfg, jetzt());
        a.wiederholung = false;
    });
    anzeige_aktualisieren();
}

// ---------------------------------------------------------------------------
// Fensterbau
// ---------------------------------------------------------------------------
#[allow(clippy::too_many_arguments)]
unsafe fn ctrl(
    eltern: HWND,
    klasse: &str,
    text: &str,
    stil: u32,
    exstil: u32,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    id: i32,
    font: HFONT,
) -> HWND {
    let (k, t) = (w(klasse), w(text));
    let h = CreateWindowExW(
        exstil,
        k.as_ptr(),
        t.as_ptr(),
        WS_CHILD | WS_VISIBLE | stil,
        px(x),
        px(y),
        px(cx),
        px(cy),
        eltern,
        id as isize as HMENU,
        GetModuleHandleW(null()),
        null(),
    );
    SendMessageW(h, WM_SETFONT, font as usize, 1);
    h
}

unsafe fn fenster_erzeugen(klasse: &str, stil: u32, exstil: u32, breite: i32, hoehe: i32, mitte: bool) -> HWND {
    let mut r = RECT { left: 0, top: 0, right: px(breite), bottom: px(hoehe) };
    AdjustWindowRectEx(&mut r, stil, 0, exstil);
    let (fb, fh) = (r.right - r.left, r.bottom - r.top);

    let mut arbeit = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut arbeit as *mut RECT as *mut c_void, 0);
    let (x, y) = if mitte {
        (arbeit.left + (arbeit.right - arbeit.left - fb) / 2, arbeit.top + (arbeit.bottom - arbeit.top - fh) / 2)
    } else {
        // rechts unten, in der Nähe des Infobereichs
        (arbeit.right - fb - px(12), arbeit.bottom - fh - px(12))
    };

    let (k, t) = (w(klasse), w(TITEL));
    CreateWindowExW(
        exstil,
        k.as_ptr(),
        t.as_ptr(),
        stil,
        x,
        y,
        fb,
        fh,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    )
}

unsafe fn hintergrund(wp: WPARAM) -> LRESULT {
    let hdc = wp as HDC;
    SetBkColor(hdc, GetSysColor(COLOR_WINDOW));
    SetTextColor(hdc, GetSysColor(COLOR_WINDOWTEXT));
    GetSysColorBrush(COLOR_WINDOW) as LRESULT
}

// ---------------------------------------------------------------------------
// Einstellungsfenster
// ---------------------------------------------------------------------------
unsafe fn einstellungen_oeffnen() {
    let vorhanden = app(|a| a.einst);
    if !vorhanden.is_null() {
        ShowWindow(vorhanden, SW_SHOWNORMAL);
        SetForegroundWindow(vorhanden);
        return;
    }
    let h = fenster_erzeugen(
        KLASSE_EINST,
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        WS_EX_CONTROLPARENT,
        380,
        336,
        false,
    );
    if h.is_null() {
        return;
    }
    app(|a| a.einst = h);
    anzeige_aktualisieren();
    ShowWindow(h, SW_SHOWNORMAL);
    SetForegroundWindow(h);
    SetFocus(GetDlgItem(h, ID_ZEIT));
}

unsafe fn einstellungen_aufbauen(h: HWND) {
    let (cfg, font) = app(|a| (a.cfg.clone(), a.font));
    let label = |y: i32, text: &str| ctrl(h, "Static", text, 0, 0, 16, y + 4, 230, 20, -1, font);

    label(14, t("Uhrzeit der Abfrage", "Time of the prompt"));
    let zeit = ctrl(h, "SysDateTimePick32", "", WS_TABSTOP | DTS_TIMEFORMAT, 0, 250, 12, 114, 26, ID_ZEIT, font);
    let mut st: SYSTEMTIME = std::mem::zeroed();
    GetLocalTime(&mut st);
    st.wHour = cfg.stunde as u16;
    st.wMinute = cfg.minute as u16;
    st.wSecond = 0;
    st.wMilliseconds = 0;
    SendMessageW(zeit, DTM_SETFORMATW, 0, ZEITFORMAT.as_ptr() as LPARAM);
    SendMessageW(zeit, DTM_SETSYSTEMTIME, GDT_VALID as WPARAM, &st as *const SYSTEMTIME as LPARAM);

    let zahl = WS_TABSTOP | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32;
    label(48, t("Vorwarnzeit (Sekunden)", "Warning time (seconds)"));
    ctrl(h, "Edit", &cfg.vorwarnung.to_string(), zahl, WS_EX_CLIENTEDGE, 250, 46, 114, 24, ID_VORWARN, font);

    label(82, t("Danach erneut fragen (Minuten)", "Ask again afterwards (minutes)"));
    ctrl(h, "Edit", &cfg.wiederholen.to_string(), zahl, WS_EX_CLIENTEDGE, 250, 80, 114, 24, ID_WIEDERHOLEN, font);
    ctrl(h, "Static", t("0 = erst am nächsten Tag wieder fragen", "0 = do not ask again until the next day"), 0, 0, 16, 108, 348, 18, -1, font);

    let check = |y: i32, text: &str, id: i32, an: bool| {
        let c = ctrl(h, "Button", text, WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0, 16, y, 348, 22, id, font);
        if an {
            SendMessageW(c, BM_SETCHECK, BST_CHECKED as WPARAM, 0);
        }
    };
    check(138, t("Abfrage aktiv", "Prompt active"), ID_AKTIV, cfg.aktiv);
    check(164, t("Programme zwangsweise beenden (ungespeichertes geht verloren)", "Force programs to close (unsaved work is lost)"), ID_ERZWINGEN, cfg.erzwingen);
    check(190, t("Mit Windows starten", "Start with Windows"), ID_AUTOSTART, autostart_aktiv());

    // Beschriftung bewusst in beiden Sprachen, damit man immer zurückfindet
    label(220, "Sprache / Language");
    let liste = WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32;
    let auswahl = ctrl(h, "ComboBox", "", liste, 0, 250, 220, 114, 120, ID_SPRACHE, font);
    for eintrag in [t("Automatisch", "Automatic"), "Deutsch", "English"] {
        let v = w(eintrag);
        SendMessageW(auswahl, CB_ADDSTRING, 0, v.as_ptr() as LPARAM);
    }
    SendMessageW(auswahl, CB_SETCURSEL, cfg.sprache.index(), 0);

    ctrl(h, "Static", "", 0, 0, 16, 262, 348, 20, ID_STATUS, font);

    ctrl(h, "Button", t("Speichern", "Save"), WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 0, 156, 294, 100, 30, ID_OK, font);
    ctrl(h, "Button", t("Abbrechen", "Cancel"), WS_TABSTOP | BS_PUSHBUTTON as u32, 0, 264, 294, 100, 30, ID_ABBRECHEN, font);
}

unsafe fn ist_angehakt(h: HWND, id: i32) -> bool {
    SendMessageW(GetDlgItem(h, id), BM_GETCHECK, 0, 0) == BST_CHECKED as LRESULT
}

/// Liest die Eingaben, prüft sie und übernimmt sie. `false` = Eingabe fehlerhaft.
unsafe fn einstellungen_uebernehmen(h: HWND) -> bool {
    let mut st: SYSTEMTIME = std::mem::zeroed();
    SendMessageW(GetDlgItem(h, ID_ZEIT), DTM_GETSYSTEMTIME, 0, &mut st as *mut SYSTEMTIME as LPARAM);

    let zahl_lesen = |id: i32, min: u32, max: u32, fehler: &str| -> Option<u32> {
        let feld = GetDlgItem(h, id);
        match text_lesen(feld).trim().parse::<u32>() {
            Ok(v) if (min..=max).contains(&v) => Some(v),
            _ => {
                meldung(h, fehler, MB_ICONWARNING);
                SetFocus(feld);
                None
            }
        }
    };
    let Some(vorwarnung) = zahl_lesen(ID_VORWARN, 10, 3600, t("Die Vorwarnzeit muss zwischen 10 und 3600 Sekunden liegen.", "The warning time must be between 10 and 3600 seconds.")) else {
        return false;
    };
    let Some(wiederholen) = zahl_lesen(ID_WIEDERHOLEN, 0, 720, t("„Erneut fragen“ muss zwischen 0 und 720 Minuten liegen.", "“Ask again” must be between 0 and 720 minutes.")) else {
        return false;
    };

    let cfg = Config {
        stunde: (st.wHour as u32).min(23),
        minute: (st.wMinute as u32).min(59),
        vorwarnung,
        wiederholen,
        aktiv: ist_angehakt(h, ID_AKTIV),
        erzwingen: ist_angehakt(h, ID_ERZWINGEN),
        sprache: Sprache::aus_index(SendMessageW(GetDlgItem(h, ID_SPRACHE), CB_GETCURSEL, 0, 0) as usize),
    };
    sprache::setzen(cfg.sprache);
    if let Err(e) = cfg.speichern() {
        meldung(h, &format!("{}\n{e}", t("Die Einstellungen konnten nicht gespeichert werden:", "The settings could not be saved:")), MB_ICONWARNING);
    }
    if !autostart_setzen(ist_angehakt(h, ID_AUTOSTART)) {
        meldung(h, t("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."), MB_ICONWARNING);
    }
    app(|a| a.cfg = cfg);
    neu_planen();
    true
}

unsafe extern "system" fn proc_einst(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            einstellungen_aufbauen(h);
            0
        }
        WM_COMMAND => {
            match loword(wp) {
                ID_OK => {
                    if einstellungen_uebernehmen(h) {
                        DestroyWindow(h);
                    }
                }
                ID_ABBRECHEN => {
                    DestroyWindow(h);
                }
                _ => {}
            }
            0
        }
        DM_GETDEFID => (DC_HASDEFID_WERT << 16) | ID_OK as isize,
        WM_CTLCOLORSTATIC => hintergrund(wp),
        WM_CLOSE => {
            DestroyWindow(h);
            0
        }
        WM_DESTROY => {
            app(|a| a.einst = null_mut());
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ---------------------------------------------------------------------------
// Countdown-Fenster
// ---------------------------------------------------------------------------
fn countdown_text(rest: u32, test: bool) -> String {
    let zeit = if rest >= 60 {
        format!("{}:{:02} {}", rest / 60, rest % 60, t("Minuten", "minutes"))
    } else {
        format!("{rest} {}", t("Sekunden", "seconds"))
    };
    match (test, en()) {
        (true, false) => format!("TEST – ohne Bestätigung in {zeit} (fährt nicht herunter)"),
        (true, true) => format!("TEST – without confirmation in {zeit} (does not shut down)"),
        (false, false) => format!("Ohne Bestätigung wird der PC in {zeit} heruntergefahren."),
        (false, true) => format!("Without confirmation the PC will shut down in {zeit}."),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ende {
    /// PC bleibt an, nach „Erneut fragen“-Minuten wieder fragen
    Anlassen,
    /// PC bleibt an, Wiederholungen abbrechen – erst zur nächsten regulären Uhrzeit wieder
    NichtMehrFragen,
    Herunterfahren,
}

unsafe fn countdown_oeffnen(test: bool) {
    if !app(|a| a.countdown).is_null() {
        return;
    }
    let sek = if test { TEST_SEKUNDEN } else { app(|a| a.cfg.vorwarnung) };
    app(|a| {
        a.rest = sek;
        a.gesamt = sek;
        a.test = test;
    });
    let h = fenster_erzeugen(
        KLASSE_COUNTDOWN,
        WS_OVERLAPPED | WS_CAPTION,
        WS_EX_TOPMOST | WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME,
        460,
        170,
        true,
    );
    if h.is_null() {
        // Ohne Fenster keine Rückfrage möglich – lieber nichts tun als ungefragt ausschalten
        neu_planen();
        return;
    }
    app(|a| a.countdown = h);
    ShowWindow(h, SW_SHOWNORMAL);
    SetForegroundWindow(h);
    SetFocus(GetDlgItem(h, ID_ANLASSEN));
    MessageBeep(MB_ICONWARNING);
}

unsafe fn countdown_aufbauen(h: HWND) {
    let (font, gross, rest, test, wiederholen) = app(|a| (a.font, a.font_gross, a.rest, a.test, a.cfg.wiederholen));
    ctrl(h, "Static", t("Der PC wird gleich heruntergefahren", "The PC is about to shut down"), 0, 0, 20, 16, 420, 30, -1, gross);
    ctrl(h, "Static", &countdown_text(rest, test), 0, 0, 20, 50, 420, 20, ID_CD_TEXT, font);
    let balken = ctrl(h, "msctls_progress32", "", PBS_SMOOTH, 0, 20, 78, 420, 16, ID_CD_BALKEN, font);
    SendMessageW(balken, PBM_SETRANGE32, 0, rest as LPARAM);
    SendMessageW(balken, PBM_SETPOS, rest as WPARAM, 0);
    // „Heute nicht mehr fragen“ nur, wenn überhaupt wiederholt würde
    if wiederholen > 0 {
        let anlassen = if en() { format!("Keep on ({wiederholen} min)") } else { format!("Anlassen ({wiederholen} Min.)") };
        ctrl(h, "Button", &anlassen, WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 0, 20, 116, 136, 36, ID_ANLASSEN, font);
        ctrl(h, "Button", t("Heute nicht mehr fragen", "Don't ask again today"), WS_TABSTOP | BS_PUSHBUTTON as u32, 0, 162, 116, 136, 36, ID_NICHT_MEHR, font);
        ctrl(h, "Button", t("Jetzt herunterfahren", "Shut down now"), WS_TABSTOP | BS_PUSHBUTTON as u32, 0, 304, 116, 136, 36, ID_JETZT, font);
    } else {
        ctrl(h, "Button", t("PC anlassen", "Keep PC on"), WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 0, 20, 116, 207, 36, ID_ANLASSEN, font);
        ctrl(h, "Button", t("Jetzt herunterfahren", "Shut down now"), WS_TABSTOP | BS_PUSHBUTTON as u32, 0, 233, 116, 207, 36, ID_JETZT, font);
    }
    SetTimer(h, TIMER_COUNTDOWN, 1000, None);
}

unsafe fn countdown_tick() {
    let (h, rest, test) = app(|a| {
        a.rest = a.rest.saturating_sub(1);
        (a.countdown, a.rest, a.test)
    });
    if h.is_null() {
        return;
    }
    text_setzen(GetDlgItem(h, ID_CD_TEXT), &countdown_text(rest, test));
    let balken = GetDlgItem(h, ID_CD_BALKEN);
    SendMessageW(balken, PBM_SETPOS, rest as WPARAM, 0);
    let zustand = if rest <= 10 { PBST_ERROR_WERT } else { PBST_NORMAL_WERT };
    SendMessageW(balken, PBM_SETSTATE_MSG, zustand, 0);
    if rest == 0 {
        countdown_ende(Ende::Herunterfahren);
    }
}

unsafe fn countdown_ende(aktion: Ende) {
    let (h, test, cfg) = app(|a| {
        let h = a.countdown;
        a.countdown = null_mut();
        (h, a.test, a.cfg.clone())
    });
    if h.is_null() {
        return;
    }
    KillTimer(h, TIMER_COUNTDOWN);
    DestroyWindow(h);

    if test {
        let text = match aktion {
            Ende::Herunterfahren => t("Test: Jetzt würde der PC heruntergefahren.", "Test: the PC would shut down now."),
            Ende::NichtMehrFragen => t("Test: Wiederholungen würden jetzt abgebrochen (PC bleibt an).", "Test: repeats would be cancelled now (PC stays on)."),
            Ende::Anlassen => return,
        };
        meldung(null_mut(), text, MB_ICONINFORMATION);
        return;
    }
    match aktion {
        Ende::Anlassen if cfg.aktiv && cfg.wiederholen > 0 => {
            app(|a| {
                a.naechste = Some(jetzt() + Duration::minutes(cfg.wiederholen as i64));
                a.wiederholung = true;
            });
            anzeige_aktualisieren();
        }
        Ende::Anlassen | Ende::NichtMehrFragen => neu_planen(),
        Ende::Herunterfahren => {
            neu_planen();
            herunterfahren(cfg.erzwingen);
        }
    }
}

unsafe fn herunterfahren(erzwingen: bool) {
    let mut cmd = Command::new("shutdown");
    cmd.args(["/s", "/t", "0"]);
    if erzwingen {
        cmd.arg("/f");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    if let Err(e) = cmd.spawn() {
        meldung(null_mut(), &format!("{}\n{e}", t("Herunterfahren fehlgeschlagen:", "Shutting down failed:")), MB_ICONERROR);
    }
}

unsafe extern "system" fn proc_countdown(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            countdown_aufbauen(h);
            0
        }
        WM_TIMER => {
            countdown_tick();
            0
        }
        WM_COMMAND => {
            match loword(wp) {
                ID_ANLASSEN => countdown_ende(Ende::Anlassen),
                ID_NICHT_MEHR => countdown_ende(Ende::NichtMehrFragen),
                ID_JETZT => countdown_ende(Ende::Herunterfahren),
                _ => {}
            }
            0
        }
        DM_GETDEFID => (DC_HASDEFID_WERT << 16) | ID_ANLASSEN as isize,
        WM_CTLCOLORSTATIC => hintergrund(wp),
        WM_CLOSE => 0, // Alt+F4 ignorieren – bitte bewusst entscheiden
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ---------------------------------------------------------------------------
// Hauptfenster (unsichtbar): Tray, Menü, Zeitprüfung
// ---------------------------------------------------------------------------
unsafe fn pruefen() {
    let (faellig, laeuft) = app(|a| (a.naechste, !a.countdown.is_null()));
    let Some(t) = faellig else { return };
    if laeuft {
        return;
    }
    let n = jetzt();
    if n < t {
        return;
    }
    if n - t > Duration::minutes(KULANZ_MINUTEN) {
        // Termin verpasst (z. B. Standby) – nicht nachträglich fragen
        neu_planen();
        return;
    }
    app(|a| a.naechste = None);
    anzeige_aktualisieren();
    countdown_oeffnen(false);
}

unsafe fn menue(h: HWND) {
    let (naechste, aktiv, laeuft, wdh) = app(|a| (a.naechste, a.cfg.aktiv, !a.countdown.is_null(), a.wiederholung));
    let m = CreatePopupMenu();
    let eintrag = |flags: u32, id: usize, text: &str| {
        let t = w(text);
        AppendMenuW(m, MF_STRING | flags, id, t.as_ptr());
    };
    let grau = |aus: bool| if aus { MF_GRAYED } else { 0 };

    eintrag(MF_GRAYED, 0, &status_text(naechste, aktiv, wdh));
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    eintrag(if aktiv { MF_CHECKED } else { MF_UNCHECKED }, M_AKTIV, t("Abfrage aktiv", "Prompt active"));
    if wdh {
        eintrag(0, M_WDH_BEENDEN, t("Wiederholungen für heute beenden", "End repeats for today"));
    }
    eintrag(grau(naechste.is_none()), M_AUSSETZEN, t("Nächste Abfrage aussetzen", "Skip next prompt"));
    eintrag(grau(laeuft), M_TEST, t("Abfrage testen (ohne Herunterfahren)", "Test prompt (without shutting down)"));
    eintrag(0, M_EINST, t("Einstellungen …", "Settings …"));
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    eintrag(0, M_BEENDEN, t("Beenden", "Quit"));
    SetMenuDefaultItem(m, M_EINST as u32, 0);

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(h);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
    PostMessageW(h, WM_NULL, 0, 0);
    DestroyMenu(m);

    match cmd as usize {
        M_AKTIV => {
            let cfg = app(|a| {
                a.cfg.aktiv = !a.cfg.aktiv;
                a.cfg.clone()
            });
            let _ = cfg.speichern();
            neu_planen();
            let einst = app(|a| a.einst);
            if !einst.is_null() {
                let wert = if cfg.aktiv { BST_CHECKED } else { BST_UNCHECKED };
                SendMessageW(GetDlgItem(einst, ID_AKTIV), BM_SETCHECK, wert as WPARAM, 0);
            }
        }
        M_AUSSETZEN => {
            app(|a| {
                if let Some(t) = a.naechste {
                    a.naechste = naechster_nach(&a.cfg, t);
                    a.wiederholung = false;
                }
            });
            anzeige_aktualisieren();
        }
        M_WDH_BEENDEN => neu_planen(),
        M_TEST => countdown_oeffnen(true),
        M_EINST => einstellungen_oeffnen(),
        M_BEENDEN => {
            DestroyWindow(h);
        }
        _ => {}
    }
}

unsafe extern "system" fn proc_haupt(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let taskbar_neu = MSG_TASKBAR_NEU.load(Ordering::Relaxed);
    if taskbar_neu != 0 && msg == taskbar_neu {
        // Explorer wurde neu gestartet – Symbol wieder anlegen
        tray(NIM_ADD, None);
        return 0;
    }
    match msg {
        WM_TRAY => {
            match (lp as u32) & 0xFFFF {
                WM_LBUTTONUP => einstellungen_oeffnen(),
                WM_RBUTTONUP => menue(h),
                _ => {}
            }
            0
        }
        WM_ZEIGEN => {
            einstellungen_oeffnen();
            0
        }
        WM_TIMER => {
            if wp == TIMER_PRUEFEN {
                pruefen();
            }
            0
        }
        WM_DESTROY => {
            tray(NIM_DELETE, None);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ---------------------------------------------------------------------------
// Start
// ---------------------------------------------------------------------------
unsafe fn klasse_registrieren(name: &str, proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT, icon_gross: HICON, icon_klein: HICON) {
    let n = w(name);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: GetModuleHandleW(null()),
        hIcon: icon_gross,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: GetSysColorBrush(COLOR_WINDOW),
        lpszMenuName: null(),
        lpszClassName: n.as_ptr(),
        hIconSm: icon_klein,
    };
    RegisterClassExW(&wc);
}

unsafe fn icon_laden(groesse_x: SYSTEM_METRICS_INDEX, groesse_y: SYSTEM_METRICS_INDEX) -> HICON {
    let icon = LoadImageW(
        GetModuleHandleW(null()),
        #[allow(clippy::manual_dangling_ptr)]
        { 1usize as *const u16 }, // MAKEINTRESOURCE(1) aus res/app.rc
        IMAGE_ICON,
        GetSystemMetrics(groesse_x),
        GetSystemMetrics(groesse_y),
        LR_DEFAULTCOLOR,
    ) as HICON;
    if icon.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        icon
    }
}

fn main() {
    let autostart = std::env::args().any(|a| a == "--autostart");

    unsafe {
        // Nur eine Instanz: läuft schon eine, deren Einstellungen öffnen
        let mutex_name = w(MUTEX_NAME);
        let _mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let k = w(KLASSE_HAUPT);
            let vorhanden = FindWindowW(k.as_ptr(), null());
            if !vorhanden.is_null() {
                PostMessageW(vorhanden, WM_ZEIGEN, 0, 0);
            }
            return;
        }

        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_DATE_CLASSES | ICC_PROGRESS_CLASS,
        };
        InitCommonControlsEx(&icc);
        DPI.store(GetDpiForSystem().max(96), Ordering::Relaxed);

        // Schriften wie im System eingestellt (Segoe UI)
        let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
        ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, ncm.cbSize, &mut ncm as *mut _ as *mut c_void, 0);
        let font = CreateFontIndirectW(&ncm.lfMessageFont);
        let mut lf = ncm.lfMessageFont;
        lf.lfHeight = lf.lfHeight * 3 / 2;
        lf.lfWeight = 600;
        let font_gross = CreateFontIndirectW(&lf);

        let icon_gross = icon_laden(SM_CXICON, SM_CYICON);
        let icon_klein = icon_laden(SM_CXSMICON, SM_CYSMICON);

        let cfg = Config::laden();
        sprache::setzen(cfg.sprache);
        let naechste = naechster_nach(&cfg, jetzt());
        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                cfg,
                naechste,
                wiederholung: false,
                haupt: null_mut(),
                einst: null_mut(),
                countdown: null_mut(),
                rest: 0,
                gesamt: 0,
                test: false,
                font,
                font_gross,
                icon_klein,
            })
        });

        klasse_registrieren(KLASSE_HAUPT, proc_haupt, icon_gross, icon_klein);
        klasse_registrieren(KLASSE_EINST, proc_einst, icon_gross, icon_klein);
        klasse_registrieren(KLASSE_COUNTDOWN, proc_countdown, icon_gross, icon_klein);

        let (k, titel) = (w(KLASSE_HAUPT), w(TITEL));
        let haupt = CreateWindowExW(
            0,
            k.as_ptr(),
            titel.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if haupt.is_null() {
            meldung(null_mut(), t("Das Programm konnte nicht gestartet werden.", "The program could not be started."), MB_ICONERROR);
            return;
        }
        app(|a| a.haupt = haupt);

        let tb = w("TaskbarCreated");
        MSG_TASKBAR_NEU.store(RegisterWindowMessageW(tb.as_ptr()), Ordering::Relaxed);

        // Autostart-Eintrag auf aktuellen Pfad der .exe auffrischen (falls verschoben)
        if autostart_aktiv() {
            autostart_setzen(true);
        }

        if autostart {
            tray(NIM_ADD, None);
        } else {
            tray(NIM_ADD, Some((TITEL, t("Läuft im Infobereich. Rechtsklick auf das Symbol öffnet das Menü.", "Running in the notification area. Right-click the icon to open the menu."))));
        }
        SetTimer(haupt, TIMER_PRUEFEN, 5000, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let (einst, countdown) = app(|a| (a.einst, a.countdown));
            if !einst.is_null() && IsDialogMessageW(einst, &msg) != 0 {
                continue;
            }
            if !countdown.is_null() && IsDialogMessageW(countdown, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        DeleteObject(font as HGDIOBJ);
        DeleteObject(font_gross as HGDIOBJ);
    }
}
