pub mod i18n;

pub use i18n::{Locale, Strings};
use thiserror::Error;

/// A single clipboard format representation (e.g. text/plain, text/html, image/png).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRepresentation {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

/// Multi-format clipboard payload captured from the OS.
#[derive(Debug, Clone)]
pub struct RawClip {
    pub representations: Vec<ClipRepresentation>,
    pub text_fallback: Option<String>,
    pub source_app: Option<String>,
}

impl RawClip {
    pub fn find_mime(&self, mime: &str) -> Option<&[u8]> {
        self.representations
            .iter()
            .find(|r| r.mime_type.eq_ignore_ascii_case(mime))
            .map(|r| r.bytes.as_slice())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScreenPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex(hex: &str, alpha: u8) -> Self {
        let s = hex.trim_start_matches('#');
        if s.len() == 6 {
            let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(100);
            let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(116);
            let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(139);
            return Self::new(r, g, b, alpha);
        }
        Self::new(100, 116, 139, alpha)
    }

    pub fn as_f32(&self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Platform-agnostic 2D drawing primitive emitted by `clipbucket-ui`
/// and executed by each OS backend's thin native painter.
#[derive(Debug, Clone)]
pub enum DrawCommand {
    FillRect {
        rect: Rect,
        color: Rgba,
    },
    FillRoundedRect {
        rect: Rect,
        radius: f32,
        color: Rgba,
    },
    StrokeRoundedRect {
        rect: Rect,
        radius: f32,
        color: Rgba,
        stroke_width: f32,
    },
    DrawText {
        rect: Rect,
        text: String,
        font_size: f32,
        color: Rgba,
        bold: bool,
        align: TextAlign,
    },
    DrawRgbaBitmap {
        rect: Rect,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    PushClip {
        rect: Rect,
    },
    PopClip,
}

/// Logical DIP-space scene produced by `clipbucket-ui`.
#[derive(Debug, Clone)]
pub struct DrawScene {
    pub width: f32,
    pub height: f32,
    pub commands: Vec<DrawCommand>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCode {
    Left,
    Right,
    Up,
    Down,
    Enter,
    Escape,
    Backspace,
    Delete,
    Tab,
    F1,
    Char(char),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyModifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayInputEvent {
    KeyDown {
        key: KeyCode,
        modifiers: KeyModifiers,
    },
    MouseWheel {
        /// Positive = scroll up/left, negative = scroll down/right.
        delta: i32,
    },
    PointerClick {
        /// Coordinates in logical DIPs relative to overlay top-left.
        x: i32,
        y: i32,
    },
    ClickOutside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenPasteDeck,
    TogglePause,
    PauseFor5Min,
    ToggleAutostart,
    OpenConfig,
    ClearUnpinned,
    QuickHelp,
    About,
    Quit,
}

#[derive(Debug, Clone)]
pub enum PlatformEvent {
    ClipboardChanged,
    HotkeyTriggered,
    OverlayInput(OverlayInputEvent),
    /// Periodic animation/countdown tick (~16–33 ms) emitted only while an overlay is visible.
    OverlayTick {
        elapsed_ms: u32,
    },
    /// Background worker thread has results ready to drain.
    WorkerReady,
    /// `config.toml` changed on disk.
    ConfigReload,
    TrayAction(TrayAction),
    Quit,
}

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("OS API error: 0x{0:08X}")]
    OsError(u32),
    #[error("Clipboard busy or locked")]
    ClipboardLocked,
    #[error("Initialization failed: {0}")]
    InitFailed(String),
}

/// Host capabilities exposed by the OS backend to the platform-agnostic controller.
pub trait PlatformHost {
    fn show_overlay(&mut self, anchor: ScreenPoint, scene: &DrawScene) -> Result<(), PlatformError>;
    fn update_overlay(&mut self, scene: &DrawScene) -> Result<(), PlatformError>;
    fn hide_overlay(&mut self);
    fn set_transient_input_grab(&mut self, enabled: bool) -> Result<(), PlatformError>;
    fn cursor_position(&self) -> ScreenPoint;
    fn caret_or_cursor_position(&self) -> ScreenPoint;
    fn is_sensitive_clipboard(&self) -> bool;
    fn read_clipboard(&self) -> Result<Option<RawClip>, PlatformError>;
    fn write_clipboard(&self, clip: &RawClip, suppression_token: u64) -> Result<(), PlatformError>;
    fn inject_paste(&self) -> Result<(), PlatformError>;
    fn set_tray_paused(&mut self, paused: bool);
    fn set_locale(&mut self, locale: Locale);
    fn toggle_autostart(&mut self);
    fn open_config_file(&self);
    fn show_about(&self);
    fn request_quit(&mut self);
}

/// Platform-agnostic application controller driven by the OS main-thread event loop.
pub trait AppController {
    fn on_event(&mut self, event: PlatformEvent, host: &mut dyn PlatformHost);
}

/// Entrypoint trait implemented by each OS backend (`clipbucket-win`, `clipbucket-mac`, `clipbucket-linux`).
pub trait PlatformApp {
    fn run(self, controller: &mut dyn AppController) -> Result<(), PlatformError>;
}
