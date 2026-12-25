use clipbucket_platform::{PlatformError, ScreenPoint};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
};

pub fn cursor_position() -> ScreenPoint {
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    ScreenPoint { x: pt.x, y: pt.y }
}

pub fn caret_or_cursor_position() -> ScreenPoint {
    let fg = unsafe { GetForegroundWindow() };
    if !fg.0.is_null() {
        let tid = unsafe { GetWindowThreadProcessId(fg, None) };
        let mut gti = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetGUIThreadInfo(tid, &mut gti) }.is_ok() && !gti.hwndCaret.0.is_null() {
            let mut pt = POINT {
                x: gti.rcCaret.left,
                y: gti.rcCaret.bottom,
            };
            if unsafe { ClientToScreen(gti.hwndCaret, &mut pt) }.as_bool() {
                return ScreenPoint { x: pt.x, y: pt.y };
            }
        }
    }
    cursor_position()
}

fn key_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if key_up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                ..Default::default()
            },
        },
    }
}

pub fn inject_paste() -> Result<(), PlatformError> {
    // Release Alt/Shift (in case Alt+V or Ctrl+Shift+V triggered) then send Ctrl+V.
    let inputs = [
        key_input(VK_MENU, true),
        key_input(VK_SHIFT, true),
        key_input(VK_CONTROL, false),
        key_input(VIRTUAL_KEY(b'V' as u16), false),
        key_input(VIRTUAL_KEY(b'V' as u16), true),
        key_input(VK_CONTROL, true),
    ];
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent != inputs.len() as u32 {
        return Err(PlatformError::OsError(sent));
    }
    Ok(())
}
