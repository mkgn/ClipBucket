use std::ptr;
use std::time::Duration;

use clipbucket_platform::{ClipRepresentation, PlatformError, RawClip};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const CF_DIB_U32: u32 = 8;
const CF_UNICODETEXT_U32: u32 = 13;
const CF_HDROP_U32: u32 = 15;
const CF_DIBV5_U32: u32 = 17;

pub(crate) struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub fn open_clipboard_with_retry(hwnd: HWND, max_attempts: u32) -> Result<ClipboardGuard, PlatformError> {
    for attempt in 0..max_attempts {
        if unsafe { OpenClipboard(hwnd) }.is_ok() {
            return Ok(ClipboardGuard);
        }
        let delay = 10u64 * (1u64 << attempt.min(3)).min(40);
        std::thread::sleep(Duration::from_millis(delay));
    }
    Err(PlatformError::ClipboardLocked)
}

fn register_format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

pub fn is_sensitive_clipboard() -> bool {
    let exclude_fmt = register_format(w!("ExcludeClipboardContentFromMonitorProcessing"));
    if exclude_fmt != 0 && unsafe { IsClipboardFormatAvailable(exclude_fmt) }.is_ok() {
        return true;
    }

    let can_include_fmt = register_format(w!("CanIncludeInClipboardHistory"));
    if can_include_fmt != 0 && unsafe { IsClipboardFormatAvailable(can_include_fmt) }.is_ok() {
        // Presence with value 0 means do not include; conservatively inspect if openable.
        if let Ok(_guard) = open_clipboard_with_retry(HWND::default(), 2) {
            if let Ok(handle) = unsafe { GetClipboardData(can_include_fmt) } {
                let hglobal = HGLOBAL(handle.0);
                let ptr = unsafe { GlobalLock(hglobal) };
                if !ptr.is_null() {
                    let val = unsafe { *(ptr as *const u32) };
                    let _ = unsafe { GlobalUnlock(hglobal) };
                    if val == 0 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn read_format_bytes(fmt: u32) -> Option<Vec<u8>> {
    if unsafe { IsClipboardFormatAvailable(fmt) }.is_err() {
        return None;
    }
    let handle = unsafe { GetClipboardData(fmt) }.ok()?;
    let hglobal = HGLOBAL(handle.0);
    let size = unsafe { GlobalSize(hglobal) };
    if size == 0 {
        return None;
    }
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, size) };
    let data = slice.to_vec();
    let _ = unsafe { GlobalUnlock(hglobal) };
    Some(data)
}

fn read_unicode_text() -> Option<String> {
    let bytes = read_format_bytes(CF_UNICODETEXT_U32)?;
    let u16s: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    let text = String::from_utf16_lossy(&u16s);
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn foreground_process_name() -> Option<String> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    let _ = unsafe { CloseHandle(handle) };
    if !ok || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    full.rsplit(['\\', '/']).next().map(|s| s.to_string())
}

pub fn read_clipboard(hwnd: HWND) -> Result<Option<RawClip>, PlatformError> {
    let _guard = open_clipboard_with_retry(hwnd, 5)?;
    let mut representations = Vec::new();
    let mut text_fallback = None;

    if let Some(text) = read_unicode_text() {
        text_fallback = Some(text.clone());
        representations.push(ClipRepresentation {
            mime_type: "text/plain".into(),
            bytes: text.into_bytes(),
        });
    }

    let html_fmt = register_format(w!("HTML Format"));
    if html_fmt != 0 {
        if let Some(bytes) = read_format_bytes(html_fmt) {
            representations.push(ClipRepresentation {
                mime_type: "text/html".into(),
                bytes,
            });
        }
    }

    let rtf_fmt = register_format(w!("Rich Text Format"));
    if rtf_fmt != 0 {
        if let Some(bytes) = read_format_bytes(rtf_fmt) {
            representations.push(ClipRepresentation {
                mime_type: "text/rtf".into(),
                bytes,
            });
        }
    }

    let png_fmt = register_format(w!("PNG"));
    if png_fmt != 0 {
        if let Some(bytes) = read_format_bytes(png_fmt) {
            representations.push(ClipRepresentation {
                mime_type: "image/png".into(),
                bytes,
            });
        }
    }

    if let Some(bytes) = read_format_bytes(CF_DIBV5_U32) {
        representations.push(ClipRepresentation {
            mime_type: "image/x-win-dibv5".into(),
            bytes,
        });
    } else if let Some(bytes) = read_format_bytes(CF_DIB_U32) {
        representations.push(ClipRepresentation {
            mime_type: "image/x-win-dib".into(),
            bytes,
        });
    }

    if let Some(hdrop_bytes) = read_format_bytes(CF_HDROP_U32) {
        if let Ok(handle) = unsafe { GetClipboardData(CF_HDROP_U32) } {
            let hdrop = HDROP(handle.0);
            let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
                    paths.push(String::from_utf16_lossy(&buf[..len as usize]));
                }
            }
            if !paths.is_empty() {
                if text_fallback.is_none() {
                    text_fallback = Some(if paths.len() == 1 {
                        format!("[File] {}", paths[0])
                    } else {
                        format!("[{} Files] {}", paths.len(), paths[0])
                    });
                }
                representations.push(ClipRepresentation {
                    mime_type: "text/uri-list".into(),
                    bytes: paths.join("\n").into_bytes(),
                });
                representations.push(ClipRepresentation {
                    mime_type: "application/x-win-hdrop".into(),
                    bytes: hdrop_bytes,
                });
            }
        }
    }

    if representations.is_empty() {
        return Ok(None);
    }

    Ok(Some(RawClip {
        representations,
        text_fallback,
        source_app: foreground_process_name(),
    }))
}

fn set_format_bytes(fmt: u32, bytes: &[u8]) -> Result<(), PlatformError> {
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }
        .map_err(|e| PlatformError::OsError(e.code().0 as u32))?;
    let dst = unsafe { GlobalLock(hglobal) };
    if dst.is_null() {
        let _ = unsafe { GlobalFree(hglobal) };
        return Err(PlatformError::OsError(0));
    }
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), dst as *mut u8, bytes.len());
        let _ = GlobalUnlock(hglobal);
    }
    if unsafe { SetClipboardData(fmt, windows::Win32::Foundation::HANDLE(hglobal.0)) }.is_err() {
        let _ = unsafe { GlobalFree(hglobal) };
        return Err(PlatformError::OsError(0));
    }
    Ok(())
}

pub fn write_clipboard(hwnd: HWND, clip: &RawClip) -> Result<(), PlatformError> {
    let _guard = open_clipboard_with_retry(hwnd, 5)?;
    unsafe {
        EmptyClipboard().map_err(|e| PlatformError::OsError(e.code().0 as u32))?;
    }

    for rep in &clip.representations {
        match rep.mime_type.as_str() {
            "text/plain" => {
                let text = String::from_utf8_lossy(&rep.bytes);
                let mut wide: Vec<u16> = text.encode_utf16().collect();
                wide.push(0);
                let byte_slice = unsafe {
                    std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
                };
                set_format_bytes(CF_UNICODETEXT_U32, byte_slice)?;
            }
            "text/html" => {
                let fmt = register_format(w!("HTML Format"));
                if fmt != 0 {
                    set_format_bytes(fmt, &rep.bytes)?;
                }
            }
            "text/rtf" => {
                let fmt = register_format(w!("Rich Text Format"));
                if fmt != 0 {
                    set_format_bytes(fmt, &rep.bytes)?;
                }
            }
            "image/png" => {
                let fmt = register_format(w!("PNG"));
                if fmt != 0 {
                    set_format_bytes(fmt, &rep.bytes)?;
                }
            }
            "image/x-win-dib" => {
                set_format_bytes(CF_DIB_U32, &rep.bytes)?;
            }
            "image/x-win-dibv5" => {
                set_format_bytes(CF_DIBV5_U32, &rep.bytes)?;
            }
            "application/x-win-hdrop" => {
                set_format_bytes(CF_HDROP_U32, &rep.bytes)?;
            }
            _ => {}
        }
    }

    Ok(())
}
