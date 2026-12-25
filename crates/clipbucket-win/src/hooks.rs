use std::cell::RefCell;
use std::collections::VecDeque;

use clipbucket_platform::{KeyCode, KeyModifiers, OverlayInputEvent, PlatformError};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F1, VK_LEFT, VK_MENU,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MOUSEWHEEL, WM_SYSKEYDOWN,
};

struct HookState {
    target_hwnd: HWND,
    kbd_hook: HHOOK,
    mouse_hook: HHOOK,
    overlay_rect: RECT,
    overlay_scale: f32,
    queue: VecDeque<OverlayInputEvent>,
}

thread_local! {
    static HOOK_STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

pub fn set_overlay_bounds(rect: RECT, scale: f32) {
    HOOK_STATE.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            st.overlay_rect = rect;
            st.overlay_scale = scale;
        }
    });
}

pub fn install_transient_hooks(target_hwnd: HWND) -> Result<(), PlatformError> {
    HOOK_STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        if borrow.is_some() {
            return Ok(());
        }
        let kbd_hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_proc), None, 0) }
            .map_err(|e| PlatformError::OsError(e.code().0 as u32))?;
        let mouse_hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) }
            .map_err(|e| {
                let _ = unsafe { UnhookWindowsHookEx(kbd_hook) };
                PlatformError::OsError(e.code().0 as u32)
            })?;
        *borrow = Some(HookState {
            target_hwnd,
            kbd_hook,
            mouse_hook,
            overlay_rect: RECT::default(),
            overlay_scale: 1.0,
            queue: VecDeque::with_capacity(16),
        });
        Ok(())
    })
}

pub fn uninstall_transient_hooks() {
    HOOK_STATE.with(|slot| {
        if let Some(st) = slot.borrow_mut().take() {
            unsafe {
                let _ = UnhookWindowsHookEx(st.kbd_hook);
                let _ = UnhookWindowsHookEx(st.mouse_hook);
            }
        }
    });
}

pub fn pop_input_event() -> Option<OverlayInputEvent> {
    HOOK_STATE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .and_then(|st| st.queue.pop_front())
    })
}

fn push_event(ev: OverlayInputEvent) {
    HOOK_STATE.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            st.queue.push_back(ev);
            let _ = unsafe {
                PostMessageW(
                    st.target_hwnd,
                    crate::WM_APP_OVERLAY_INPUT,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    });
}

fn current_modifiers() -> KeyModifiers {
    let down = |vk: u16| unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 };
    KeyModifiers {
        ctrl: down(VK_CONTROL.0),
        shift: down(VK_SHIFT.0),
        alt: down(VK_MENU.0),
    }
}

fn vk_to_keycode(vk: u32, shift: bool) -> Option<KeyCode> {
    match vk as u16 {
        x if x == VK_LEFT.0 => Some(KeyCode::Left),
        x if x == VK_RIGHT.0 => Some(KeyCode::Right),
        x if x == VK_UP.0 => Some(KeyCode::Up),
        x if x == VK_DOWN.0 => Some(KeyCode::Down),
        x if x == VK_RETURN.0 => Some(KeyCode::Enter),
        x if x == VK_ESCAPE.0 => Some(KeyCode::Escape),
        x if x == VK_BACK.0 => Some(KeyCode::Backspace),
        x if x == VK_DELETE.0 => Some(KeyCode::Delete),
        x if x == VK_TAB.0 => Some(KeyCode::Tab),
        x if x == VK_F1.0 => Some(KeyCode::F1),
        x if x == VK_SPACE.0 => Some(KeyCode::Char(' ')),
        0x41..=0x5A => {
            let ch = if shift {
                (vk as u8) as char
            } else {
                ((vk as u8) as char).to_ascii_lowercase()
            };
            Some(KeyCode::Char(ch))
        }
        0x30..=0x39 => Some(KeyCode::Char((vk as u8) as char)),
        _ => None,
    }
}

unsafe extern "system" fn kbd_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && (wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN) {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if (info.flags.0 & LLKHF_INJECTED.0) == 0 {
            let mods = current_modifiers();
            if let Some(key) = vk_to_keycode(info.vkCode, mods.shift) {
                push_event(OverlayInputEvent::KeyDown {
                    key,
                    modifiers: mods,
                });
                return LRESULT(1); // Consume so foreground app does not receive overlay navigation
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        match msg {
            WM_MOUSEWHEEL => {
                let delta = ((info.mouseData >> 16) as i16) as i32;
                push_event(OverlayInputEvent::MouseWheel { delta });
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                let inside = HOOK_STATE.with(|slot| {
                    slot.borrow().as_ref().map(|st| {
                        let r = st.overlay_rect;
                        let pt = info.pt;
                        if pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom {
                            let lx = ((pt.x - r.left) as f32 / st.overlay_scale) as i32;
                            let ly = ((pt.y - r.top) as f32 / st.overlay_scale) as i32;
                            Some((lx, ly))
                        } else {
                            None
                        }
                    })
                });
                match inside {
                    Some(Some((lx, ly))) => {
                        push_event(OverlayInputEvent::PointerClick { x: lx, y: ly });
                        return LRESULT(1);
                    }
                    Some(None) => {
                        push_event(OverlayInputEvent::ClickOutside);
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}
