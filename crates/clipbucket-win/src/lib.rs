#![cfg(windows)]

mod clipboard;
mod hooks;
mod input;
mod renderer;
mod tray;

use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use clipbucket_platform::{
    AppController, DrawScene, Locale, PlatformApp, PlatformError, PlatformEvent, PlatformHost,
    RawClip, ScreenPoint,
};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS,
    HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION_MODIFIED, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardSequenceNumber, RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW, GetMessageW,
    KillTimer, LoadCursorW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetCursor, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, HWND_MESSAGE, HWND_TOPMOST,
    IDC_ARROW, MA_NOACTIVATE, MB_ICONINFORMATION, MB_OK, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_HIDE, WINDOW_EX_STYLE, WM_APP, WM_CLIPBOARDUPDATE, WM_COMMAND, WM_HOTKEY,
    WM_MOUSEACTIVATE, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const HOTKEY_PASTE_DECK: i32 = 1;
const TIMER_OVERLAY_TICK: usize = 1;
pub(crate) const WM_APP_TRAY: u32 = WM_APP + 1;
pub(crate) const WM_APP_OVERLAY_INPUT: u32 = WM_APP + 2;
pub(crate) const WM_APP_WORKER_READY: u32 = WM_APP + 3;
pub(crate) const WM_APP_CONFIG_RELOAD: u32 = WM_APP + 4;
pub(crate) const WM_APP_SHOW_DECK: u32 = WM_APP + 5;

/// Detects the current Windows UI language and maps it to a supported Tier-1 `Locale`.
pub fn detect_os_locale() -> Locale {
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    let primary = lang_id & 0x03FF;
    match primary {
        0x04 => Locale::ZhCn, // LANG_CHINESE (Simplified default)
        0x11 => Locale::Ja,   // LANG_JAPANESE
        0x0A => Locale::Es,   // LANG_SPANISH
        0x07 => Locale::De,   // LANG_GERMAN
        0x0C => Locale::Fr,   // LANG_FRENCH
        0x16 => Locale::PtBr, // LANG_PORTUGUESE
        _ => Locale::En,
    }
}

const RUN_KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE_NAME: PCWSTR = w!("ClipBucket");

pub fn is_autostart_enabled() -> bool {
    if is_msix_packaged() {
        return false;
    }
    let mut hkey = HKEY::default();
    let res = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_READ, &mut hkey) };
    if res.is_err() {
        return false;
    }
    let mut data_len = 0u32;
    let exists = unsafe {
        RegQueryValueExW(hkey, RUN_VALUE_NAME, None, None, None, Some(&mut data_len))
    }
    .is_ok();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    exists
}

fn set_autostart_registry(enabled: bool) -> bool {
    let mut hkey = HKEY::default();
    let res = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_SET_VALUE, &mut hkey) };
    if res.is_err() {
        return false;
    }
    let ok = if enabled {
        if let Ok(exe) = std::env::current_exe() {
            let quoted = format!("\"{}\"", exe.to_string_lossy());
            let wide: Vec<u16> = quoted.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = unsafe {
                std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
            };
            unsafe { RegSetValueExW(hkey, RUN_VALUE_NAME, 0, REG_SZ, Some(bytes)) }.is_ok()
        } else {
            false
        }
    } else {
        unsafe { RegDeleteValueW(hkey, RUN_VALUE_NAME) }.is_ok()
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    ok
}

/// Returns `true` when running inside an MSIX / Microsoft Store package identity
/// (where the installation directory under `WindowsApps` is read-only).
pub fn is_msix_packaged() -> bool {
    let mut len = 0u32;
    let err = unsafe { GetCurrentPackageFullName(&mut len, windows::core::PWSTR::null()) };
    err == ERROR_INSUFFICIENT_BUFFER || err == ERROR_SUCCESS
}

/// Guard holding the single-instance Win32 mutex for the process lifetime.
pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Acquires the single-instance mutex. If another ClipBucket instance is already running,
/// signals it to open the Paste Deck and returns `None` so this process can exit cleanly.
pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let handle = unsafe { CreateMutexW(None, false, w!("Local\\ClipBucketSingleInstance")) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            if let Ok(existing) = FindWindowExW(
                HWND_MESSAGE,
                None,
                w!("ClipBucketMessageWindow"),
                PCWSTR::null(),
            ) {
                if !existing.0.is_null() {
                    let _ = PostMessageW(existing, WM_APP_SHOW_DECK, WPARAM(0), LPARAM(0));
                }
            }
            let _ = CloseHandle(handle);
        }
        return None;
    }
    Some(SingleInstanceGuard(handle))
}

struct WinState {
    msg_hwnd: HWND,
    overlay_hwnd: HWND,
    painter: renderer::GdiSoftPainter,
    tray: tray::TrayIcon,
    overlay_visible: bool,
    overlay_rect: RECT,
    overlay_dpi: f32,
    last_tick: Instant,
    suppression_seq: AtomicU32,
    suppression_until: RefCell<Option<Instant>>,
    paused: bool,
    locale: Locale,
    quit_requested: bool,
    config_path: PathBuf,
}

thread_local! {
    static APP_CTX: RefCell<Option<AppCtx>> = const { RefCell::new(None) };
}

struct AppCtx {
    host: WinPlatformHost,
    controller: *mut (dyn AppController + 'static),
}

pub struct WinPlatformHost {
    state: WinState,
}

impl WinPlatformHost {
    fn clamp_to_monitor(&self, anchor: ScreenPoint, phys_w: i32, phys_h: i32) -> (i32, i32, f32) {
        let pt = POINT {
            x: anchor.x,
            y: anchor.y,
        };
        let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let scale = (dpi_x as f32 / 96.0).max(1.0);

        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        };

        let offset = (14.0 * scale) as i32;
        let mut x = anchor.x + offset;
        let mut y = anchor.y + offset;

        if x + phys_w > work.right {
            x = (work.right - phys_w).max(work.left);
        }
        if y + phys_h > work.bottom {
            y = (anchor.y - phys_h - offset).max(work.top);
        }
        x = x.max(work.left);
        y = y.max(work.top);
        (x, y, scale)
    }

    fn is_suppressed(&self) -> bool {
        if let Some(until) = *self.state.suppression_until.borrow() {
            if Instant::now() < until {
                let current_seq = unsafe { GetClipboardSequenceNumber() };
                let expected = self.state.suppression_seq.load(Ordering::Relaxed);
                if current_seq == expected || current_seq == expected.wrapping_add(1) {
                    return true;
                }
            }
        }
        false
    }
}

impl PlatformHost for WinPlatformHost {
    fn show_overlay(&mut self, anchor: ScreenPoint, scene: &DrawScene) -> Result<(), PlatformError> {
        let pt = POINT {
            x: anchor.x,
            y: anchor.y,
        };
        let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let scale = (dpi_x as f32 / 96.0).max(1.0);

        let phys_w = (scene.width * scale).ceil() as i32;
        let phys_h = (scene.height * scale).ceil() as i32;
        let (x, y, _) = self.clamp_to_monitor(anchor, phys_w, phys_h);

        self.state.overlay_dpi = scale;
        self.state.overlay_rect = RECT {
            left: x,
            top: y,
            right: x + phys_w,
            bottom: y + phys_h,
        };
        hooks::set_overlay_bounds(self.state.overlay_rect, scale);

        self.state
            .painter
            .render_to_layered_window(self.state.overlay_hwnd, x, y, scale, scene)?;

        unsafe {
            let _ = SetWindowPos(
                self.state.overlay_hwnd,
                HWND_TOPMOST,
                x,
                y,
                phys_w,
                phys_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            SetTimer(self.state.msg_hwnd, TIMER_OVERLAY_TICK, 30, None);
        }

        self.state.overlay_visible = true;
        self.state.last_tick = Instant::now();
        Ok(())
    }

    fn update_overlay(&mut self, scene: &DrawScene) -> Result<(), PlatformError> {
        if !self.state.overlay_visible {
            return Ok(());
        }
        let scale = self.state.overlay_dpi;
        let x = self.state.overlay_rect.left;
        let y = self.state.overlay_rect.top;
        let phys_w = (scene.width * scale).ceil() as i32;
        let phys_h = (scene.height * scale).ceil() as i32;
        self.state.overlay_rect = RECT {
            left: x,
            top: y,
            right: x + phys_w,
            bottom: y + phys_h,
        };
        hooks::set_overlay_bounds(self.state.overlay_rect, scale);

        self.state
            .painter
            .render_to_layered_window(self.state.overlay_hwnd, x, y, scale, scene)
    }

    fn hide_overlay(&mut self) {
        if self.state.overlay_visible {
            self.state.overlay_visible = false;
            self.state.painter.release_surfaces();
            unsafe {
                let _ = KillTimer(self.state.msg_hwnd, TIMER_OVERLAY_TICK);
                let _ = ShowWindow(self.state.overlay_hwnd, SW_HIDE);
            }
        }
    }

    fn set_transient_input_grab(&mut self, enabled: bool) -> Result<(), PlatformError> {
        if enabled {
            hooks::install_transient_hooks(self.state.msg_hwnd)
        } else {
            hooks::uninstall_transient_hooks();
            Ok(())
        }
    }

    fn cursor_position(&self) -> ScreenPoint {
        input::cursor_position()
    }

    fn caret_or_cursor_position(&self) -> ScreenPoint {
        input::caret_or_cursor_position()
    }

    fn is_sensitive_clipboard(&self) -> bool {
        clipboard::is_sensitive_clipboard()
    }

    fn read_clipboard(&self) -> Result<Option<RawClip>, PlatformError> {
        clipboard::read_clipboard(self.state.msg_hwnd)
    }

    fn write_clipboard(&self, clip: &RawClip, _suppression_token: u64) -> Result<(), PlatformError> {
        let before = unsafe { GetClipboardSequenceNumber() };
        self.state
            .suppression_seq
            .store(before.wrapping_add(1), Ordering::Relaxed);
        *self.state.suppression_until.borrow_mut() =
            Some(Instant::now() + Duration::from_millis(500));
        clipboard::write_clipboard(self.state.msg_hwnd, clip)?;
        let after = unsafe { GetClipboardSequenceNumber() };
        self.state.suppression_seq.store(after, Ordering::Relaxed);
        Ok(())
    }

    fn inject_paste(&self) -> Result<(), PlatformError> {
        input::inject_paste()
    }

    fn set_tray_paused(&mut self, paused: bool) {
        self.state.paused = paused;
    }

    fn set_locale(&mut self, locale: Locale) {
        self.state.locale = locale;
    }

    fn toggle_autostart(&mut self) {
        let s = self.state.locale.strings();
        if is_msix_packaged() {
            let _ = Command::new("explorer.exe")
                .raw_arg("ms-settings:startupapps")
                .spawn();
            self.state
                .tray
                .show_notification(s.notify_autostart_msix_title, s.notify_autostart_msix_body);
        } else {
            let next = !is_autostart_enabled();
            let _ = set_autostart_registry(next);
        }
    }

    fn open_config_file(&self) {
        // Avoid ShellExecuteW (which loads the Shell/UWP COM stack into our process).
        // Pass a single explicitly quoted path directly to explorer.exe via raw_arg
        // so commas and spaces are never misparsed as flags; fall back to notepad.exe.
        let path_str = self.state.config_path.to_string_lossy();
        let quoted = format!("\"{path_str}\"");
        if Command::new("explorer.exe").raw_arg(&quoted).spawn().is_err() {
            let _ = Command::new("notepad.exe").arg(&self.state.config_path).spawn();
        }
    }

    fn show_about(&self) {
        let s = self.state.locale.strings();
        let title_w = HSTRING::from(s.about_title);
        let text = format!(
            "ClipBucket v{}\n{}\n\n{}\n\nWebsite: https://nerveandnode.dev/clip-bucket\nGitHub: https://github.com/mkgn/ClipBucket",
            env!("CARGO_PKG_VERSION"),
            s.about_publisher,
            s.about_tagline
        );
        let _ = std::thread::Builder::new()
            .name("clipbucket-about".into())
            .spawn(move || {
                let text_w = HSTRING::from(text);
                unsafe {
                    let _ = MessageBoxW(
                        HWND::default(),
                        &text_w,
                        &title_w,
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
            });
    }

    fn request_quit(&mut self) {
        self.state.quit_requested = true;
        unsafe { PostQuitMessage(0) };
    }
}

pub struct WinPlatformApp {
    config_path: PathBuf,
    initial_locale: Locale,
    show_on_startup: bool,
    on_hwnd_ready: Option<Box<dyn FnOnce(Arc<dyn Fn() + Send + Sync>)>>,
}

impl WinPlatformApp {
    pub fn new(config_path: PathBuf) -> Self {
        Self {
            config_path,
            initial_locale: detect_os_locale(),
            show_on_startup: false,
            on_hwnd_ready: None,
        }
    }

    pub fn with_locale(mut self, locale: Locale) -> Self {
        self.initial_locale = locale;
        self
    }

    pub fn with_show_on_startup(mut self, show: bool) -> Self {
        self.show_on_startup = show;
        self
    }

    pub fn with_worker_notifier<F>(mut self, f: F) -> Self
    where
        F: FnOnce(Arc<dyn Fn() + Send + Sync>) + 'static,
    {
        self.on_hwnd_ready = Some(Box::new(f));
        self
    }
}

impl PlatformApp for WinPlatformApp {
    fn run(mut self, controller: &mut dyn AppController) -> Result<(), PlatformError> {
        let notifier = self.on_hwnd_ready.take();
        let result = run_inner(
            controller,
            self.config_path,
            self.initial_locale,
            self.show_on_startup,
            notifier,
        );

        hooks::uninstall_transient_hooks();
        result
    }
}

fn run_inner(
    controller: &mut dyn AppController,
    config_path: PathBuf,
    initial_locale: Locale,
    show_on_startup: bool,
    on_hwnd_ready: Option<Box<dyn FnOnce(Arc<dyn Fn() + Send + Sync>)>>,
) -> Result<(), PlatformError> {
    let hinstance = unsafe {
        GetModuleHandleW(None)
            .map_err(|e| PlatformError::InitFailed(format!("GetModuleHandleW: {e}")))?
    };

    let msg_class = w!("ClipBucketMessageWindow");
    let overlay_class = w!("ClipBucketOverlayWindow");

    let wc_msg = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(msg_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: msg_class,
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc_msg) };

    let arrow_cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc_overlay = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(overlay_wnd_proc),
        hInstance: hinstance.into(),
        hCursor: arrow_cursor,
        lpszClassName: overlay_class,
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc_overlay) };

    let msg_hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            msg_class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        )
        .map_err(|e| PlatformError::InitFailed(format!("CreateWindowExW msg: {e}")))?
    };

    let overlay_ex_style = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
    let overlay_hwnd = unsafe {
        CreateWindowExW(
            overlay_ex_style,
            overlay_class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| PlatformError::InitFailed(format!("CreateWindowExW overlay: {e}")))?
    };

    unsafe {
        AddClipboardFormatListener(msg_hwnd)
            .map_err(|e| PlatformError::InitFailed(format!("AddClipboardFormatListener: {e}")))?;
        RegisterHotKey(
            msg_hwnd,
            HOTKEY_PASTE_DECK,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
            b'V' as u32,
        )
        .map_err(|e| PlatformError::InitFailed(format!("RegisterHotKey Ctrl+Shift+V: {e}")))?;
    }

    let s = initial_locale.strings();
    let painter = renderer::GdiSoftPainter::new()?;
    let tray = tray::TrayIcon::new(msg_hwnd)?;
    tray.show_notification(s.notify_running_title, s.notify_running_body);

    let host = WinPlatformHost {
        state: WinState {
            msg_hwnd,
            overlay_hwnd,
            painter,
            tray,
            overlay_visible: false,
            overlay_rect: RECT::default(),
            overlay_dpi: 1.0,
            last_tick: Instant::now(),
            suppression_seq: AtomicU32::new(0),
            suppression_until: RefCell::new(None),
            paused: false,
            locale: initial_locale,
            quit_requested: false,
            config_path: config_path.clone(),
        },
    };

    if let Some(cb) = on_hwnd_ready {
        let hwnd_raw = msg_hwnd.0 as isize;
        cb(Arc::new(move || unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut core::ffi::c_void),
                WM_APP_WORKER_READY,
                WPARAM(0),
                LPARAM(0),
            );
        }));
    }

    spawn_config_watcher(msg_hwnd, config_path);

    if show_on_startup {
        unsafe {
            let _ = PostMessageW(msg_hwnd, WM_APP_SHOW_DECK, WPARAM(0), LPARAM(0));
        }
    }

    // SAFETY: `controller` lives for the entire duration of `run_inner` and `APP_CTX`
    // is unconditionally cleared before `run_inner` returns.
    let controller_ptr: *mut (dyn AppController + 'static) =
        unsafe { std::mem::transmute::<*mut dyn AppController, *mut (dyn AppController + 'static)>(controller) };
    APP_CTX.with(|slot| {
        *slot.borrow_mut() = Some(AppCtx {
            host,
            controller: controller_ptr,
        });
    });

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    APP_CTX.with(|slot| {
        if let Some(mut ctx) = slot.borrow_mut().take() {
            ctx.host.hide_overlay();
            let _ = ctx.host.set_transient_input_grab(false);
            ctx.host.state.tray.remove();
            unsafe {
                let _ = UnregisterHotKey(ctx.host.state.msg_hwnd, HOTKEY_PASTE_DECK);
                let _ = RemoveClipboardFormatListener(ctx.host.state.msg_hwnd);
                let _ = DestroyWindow(ctx.host.state.overlay_hwnd);
                let _ = DestroyWindow(ctx.host.state.msg_hwnd);
            }
        }
    });

    Ok(())
}

fn dispatch_event(event: PlatformEvent) {
    APP_CTX.with(|slot| {
        let mut borrow = slot.borrow_mut();
        if let Some(ctx) = borrow.as_mut() {
            let ctrl = unsafe { &mut *ctx.controller };
            ctrl.on_event(event, &mut ctx.host);
        }
    });
}

unsafe extern "system" fn msg_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            let skip = APP_CTX.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|ctx| ctx.host.is_suppressed())
                    .unwrap_or(false)
            });
            if !skip {
                dispatch_event(PlatformEvent::ClipboardChanged);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_PASTE_DECK {
                dispatch_event(PlatformEvent::HotkeyTriggered);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_OVERLAY_TICK {
                let elapsed_ms = APP_CTX.with(|slot| {
                    let mut borrow = slot.borrow_mut();
                    if let Some(ctx) = borrow.as_mut() {
                        let now = Instant::now();
                        let dt = now.saturating_duration_since(ctx.host.state.last_tick);
                        ctx.host.state.last_tick = now;
                        dt.as_millis().min(250) as u32
                    } else {
                        0
                    }
                });
                if elapsed_ms > 0 {
                    dispatch_event(PlatformEvent::OverlayTick { elapsed_ms });
                }
            }
            LRESULT(0)
        }
        WM_APP_OVERLAY_INPUT => {
            while let Some(ev) = hooks::pop_input_event() {
                dispatch_event(PlatformEvent::OverlayInput(ev));
            }
            LRESULT(0)
        }
        WM_APP_WORKER_READY => {
            dispatch_event(PlatformEvent::WorkerReady);
            LRESULT(0)
        }
        WM_APP_CONFIG_RELOAD => {
            dispatch_event(PlatformEvent::ConfigReload);
            LRESULT(0)
        }
        WM_APP_SHOW_DECK => {
            dispatch_event(PlatformEvent::HotkeyTriggered);
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let (paused, locale) = APP_CTX.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|ctx| (ctx.host.state.paused, ctx.host.state.locale))
                    .unwrap_or((false, Locale::En))
            });
            let autostart = is_autostart_enabled();
            if let Some(action) = tray::handle_tray_message(hwnd, lparam, paused, autostart, locale)
            {
                dispatch_event(PlatformEvent::TrayAction(action));
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            if let Some(action) = tray::action_from_command(wparam) {
                dispatch_event(PlatformEvent::TrayAction(action));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_ARROW) } {
                unsafe { SetCursor(cursor) };
            }
            LRESULT(1)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn spawn_config_watcher(msg_hwnd: HWND, config_path: PathBuf) {
    let Some(dir) = config_path.parent().map(|p| p.to_path_buf()) else {
        return;
    };
    let Some(target_name) = config_path.file_name().map(|n| n.to_os_string()) else {
        return;
    };
    let hwnd_raw = msg_hwnd.0 as isize;

    let _ = std::thread::Builder::new()
        .name("clipbucket-cfg-watch".into())
        .spawn(move || {
            let dir_w = HSTRING::from(dir.as_os_str());
            let Ok(handle) = (unsafe {
                CreateFileW(
                    &dir_w,
                    FILE_LIST_DIRECTORY.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS,
                    None,
                )
            }) else {
                return;
            };

            let mut buf = [0u8; 4096];
            let mut bytes_returned = 0u32;
            loop {
                let ok = unsafe {
                    ReadDirectoryChangesW(
                        handle,
                        buf.as_mut_ptr() as *mut core::ffi::c_void,
                        buf.len() as u32,
                        false,
                        FILE_NOTIFY_CHANGE_LAST_WRITE,
                        Some(&mut bytes_returned),
                        None,
                        None,
                    )
                };
                if ok.is_err() {
                    break;
                }

                let mut offset = 0usize;
                let mut matched = false;
                while offset + std::mem::size_of::<FILE_NOTIFY_INFORMATION>() <= bytes_returned as usize {
                    let info = unsafe {
                        &*(buf.as_ptr().add(offset) as *const FILE_NOTIFY_INFORMATION)
                    };
                    let name_len = (info.FileNameLength as usize) / 2;
                    let name_slice =
                        unsafe { std::slice::from_raw_parts(info.FileName.as_ptr(), name_len) };
                    let name = std::ffi::OsString::from(String::from_utf16_lossy(name_slice));
                    if name.eq_ignore_ascii_case(&target_name)
                        && info.Action == FILE_ACTION_MODIFIED
                    {
                        matched = true;
                        break;
                    }
                    if info.NextEntryOffset == 0 {
                        break;
                    }
                    offset += info.NextEntryOffset as usize;
                }

                if matched {
                    std::thread::sleep(Duration::from_millis(60));
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut core::ffi::c_void),
                            WM_APP_CONFIG_RELOAD,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            unsafe {
                let _ = CloseHandle(handle);
            }
        });
}
