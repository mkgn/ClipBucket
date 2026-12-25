use clipbucket_platform::{Locale, PlatformError, TrayAction};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, SetForegroundWindow,
    TrackPopupMenu, IDI_APPLICATION, MF_CHECKED, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, WM_LBUTTONUP, WM_RBUTTONUP,
};

const TRAY_UID: u32 = 1;
const CMD_OPEN_DECK: usize = 1001;
const CMD_TOGGLE_PAUSE: usize = 1002;
const CMD_PAUSE_5M: usize = 1007;
const CMD_TOGGLE_AUTOSTART: usize = 1009;
const CMD_OPEN_CONFIG: usize = 1003;
const CMD_CLEAR_UNPINNED: usize = 1004;
const CMD_QUICK_HELP: usize = 1008;
const CMD_ABOUT: usize = 1005;
const CMD_QUIT: usize = 1006;

pub struct TrayIcon {
    hwnd: HWND,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Result<Self, PlatformError> {
        let hinst = unsafe { GetModuleHandleW(None) }.ok();
        let icon = hinst
            .and_then(|h| unsafe { LoadIconW(h, PCWSTR(1 as *const u16)) }.ok())
            .or_else(|| unsafe { LoadIconW(None, IDI_APPLICATION) }.ok())
            .ok_or_else(|| PlatformError::InitFailed("LoadIconW failed".into()))?;

        let mut tip = [0u16; 128];
        for (i, ch) in "ClipBucket".encode_utf16().enumerate() {
            tip[i] = ch;
        }

        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: crate::WM_APP_TRAY,
            hIcon: icon,
            szTip: tip,
            ..Default::default()
        };

        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
        if !ok {
            return Err(PlatformError::InitFailed(
                "Shell_NotifyIconW(NIM_ADD) failed".into(),
            ));
        }

        Ok(Self { hwnd, added: true })
    }

    pub fn show_notification(&self, title: &str, body: &str) {
        if !self.added {
            return;
        }
        let mut info_title = [0u16; 64];
        for (i, ch) in title.encode_utf16().take(63).enumerate() {
            info_title[i] = ch;
        }
        let mut info_body = [0u16; 256];
        for (i, ch) in body.encode_utf16().take(255).enumerate() {
            info_body[i] = ch;
        }
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uFlags: NIF_INFO,
            szInfoTitle: info_title,
            szInfo: info_body,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }

    pub fn remove(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_UID,
                ..Default::default()
            };
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
            self.added = false;
        }
    }
}

pub fn handle_tray_message(
    hwnd: HWND,
    lparam: LPARAM,
    paused: bool,
    autostart: bool,
    locale: Locale,
) -> Option<TrayAction> {
    let event = (lparam.0 & 0xFFFF) as u32;
    match event {
        WM_LBUTTONUP => Some(TrayAction::OpenPasteDeck),
        WM_RBUTTONUP => {
            show_context_menu(hwnd, paused, autostart, locale);
            None
        }
        _ => None,
    }
}

fn show_context_menu(hwnd: HWND, paused: bool, autostart: bool, locale: Locale) {
    let s = locale.strings();
    unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let open_deck = HSTRING::from(s.tray_open_deck);
        let pause_label = HSTRING::from(if paused { s.tray_resume } else { s.tray_pause });
        let pause_5m = HSTRING::from(s.tray_pause_5m);
        let autostart_label = HSTRING::from(s.tray_autostart);
        let open_cfg = HSTRING::from(s.tray_open_config);
        let clear = HSTRING::from(s.tray_clear_unpinned);
        let help = HSTRING::from(s.tray_quick_help);
        let about = HSTRING::from(s.tray_about);
        let quit = HSTRING::from(s.tray_quit);

        let _ = AppendMenuW(hmenu, MF_STRING, CMD_OPEN_DECK, &open_deck);
        let _ = AppendMenuW(hmenu, MF_STRING, CMD_TOGGLE_PAUSE, &pause_label);
        let _ = AppendMenuW(hmenu, MF_STRING, CMD_PAUSE_5M, &pause_5m);
        let autostart_flags = if autostart {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        let _ = AppendMenuW(hmenu, autostart_flags, CMD_TOGGLE_AUTOSTART, &autostart_label);
        let _ = AppendMenuW(hmenu, MF_STRING, CMD_OPEN_CONFIG, &open_cfg);
        let _ = AppendMenuW(hmenu, MF_STRING, CMD_CLEAR_UNPINNED, &clear);
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(hmenu, MF_STRING, CMD_QUICK_HELP, &help);
        let _ = AppendMenuW(hmenu, MF_STRING, CMD_ABOUT, &about);
        let _ = AppendMenuW(hmenu, MF_STRING, CMD_QUIT, &quit);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(hmenu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(hmenu);
    }
}

pub fn action_from_command(wparam: WPARAM) -> Option<TrayAction> {
    match wparam.0 & 0xFFFF {
        CMD_OPEN_DECK => Some(TrayAction::OpenPasteDeck),
        CMD_TOGGLE_PAUSE => Some(TrayAction::TogglePause),
        CMD_PAUSE_5M => Some(TrayAction::PauseFor5Min),
        CMD_TOGGLE_AUTOSTART => Some(TrayAction::ToggleAutostart),
        CMD_OPEN_CONFIG => Some(TrayAction::OpenConfig),
        CMD_CLEAR_UNPINNED => Some(TrayAction::ClearUnpinned),
        CMD_QUICK_HELP => Some(TrayAction::QuickHelp),
        CMD_ABOUT => Some(TrayAction::About),
        CMD_QUIT => Some(TrayAction::Quit),
        _ => None,
    }
}
