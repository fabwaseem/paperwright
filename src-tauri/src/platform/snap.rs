// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Windows 11 shows its snap layouts over a maximise button only when a window
//! answers "maximise button" there. The web page cannot, so a small invisible
//! window lies over the drawn button, answers for it and passes hover and clicks on.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// The drawn button: width, height and distance from the right edge in CSS pixels.
const WIDTH: i32 = 46;
const HEIGHT: i32 = 36;
const RIGHT: i32 = 92;

static HOVER: OnceLock<Box<dyn Fn(bool) + Send + Sync>> = OnceLock::new();
/// How large the interface is drawn, in percent.
static SIZE: AtomicI32 = AtomicI32::new(100);
static PLACED: OnceLock<(isize, isize)> = OnceLock::new();
static HOT: AtomicBool = AtomicBool::new(false);
static DOWN: AtomicBool = AtomicBool::new(false);

fn hot(on: bool) {
    if HOT.swap(on, Ordering::Relaxed) != on
        && let Some(f) = HOVER.get()
    {
        f(on);
    }
}

/// The drawn buttons grew or shrank with the interface.
pub fn resized(percent: i32) {
    SIZE.store(percent, Ordering::Relaxed);
    if let Some((parent, child)) = PLACED.get() {
        // SAFETY: both windows belong to this process and live as long as it does.
        unsafe { place(HWND(*parent as _), HWND(*child as _)) };
    }
}

/// Must run on the thread that owns the window.
pub fn attach(parent: isize, hover: Box<dyn Fn(bool) + Send + Sync>) {
    if HOVER.set(hover).is_err() {
        return;
    }
    let parent = HWND(parent as _);
    // SAFETY: plain Win32 calls on a window this process owns; both procedures are 'static.
    unsafe {
        let instance = GetModuleHandleW(None).ok().map(|h| HINSTANCE(h.0));
        let class = WNDCLASSW {
            lpfnWndProc: Some(button),
            hInstance: instance.unwrap_or_default(),
            lpszClassName: w!("PAPERWRIGHT_MAXIMISE"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let made = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("PAPERWRIGHT_MAXIMISE"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            0,
            0,
            1,
            1,
            Some(parent),
            None,
            instance,
            None,
        );
        match made {
            Ok(child) => {
                let _ = PLACED.set((parent.0 as isize, child.0 as isize));
                place(parent, child);
                let _ = SetWindowSubclass(parent, Some(follow), 0x5057, child.0 as usize);
            }
            Err(e) => tracing::warn!("no snap layouts: {e}"),
        }
    }
}

unsafe fn place(parent: HWND, child: HWND) {
    let mut r = RECT::default();
    unsafe {
        if GetClientRect(parent, &mut r).is_err() {
            return;
        }
        let px = |v: i32| v * GetDpiForWindow(parent) as i32 * SIZE.load(Ordering::Relaxed) / 9600;
        let _ = SetWindowPos(
            child,
            Some(HWND_TOP),
            r.right - px(RIGHT),
            0,
            px(WIDTH),
            px(HEIGHT),
            SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
}

unsafe extern "system" fn follow(
    parent: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    child: usize,
) -> LRESULT {
    unsafe {
        let r = DefSubclassProc(parent, msg, wp, lp);
        if msg == WM_SIZE || msg == WM_DPICHANGED {
            place(parent, HWND(child as _));
        }
        r
    }
}

unsafe extern "system" fn button(me: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Ok(parent) = GetParent(me) else {
            return DefWindowProcW(me, msg, wp, lp);
        };
        match msg {
            WM_NCHITTEST => {
                let mut r = RECT::default();
                let y = (lp.0 >> 16) as i16 as i32;
                // Leave the top edge to window resizing.
                if !IsZoomed(parent).as_bool()
                    && GetWindowRect(me, &mut r).is_ok()
                    && y < r.top + GetSystemMetricsForDpi(SM_CYFRAME, GetDpiForWindow(me))
                {
                    return LRESULT(HTTRANSPARENT as _);
                }
                LRESULT(HTMAXBUTTON as _)
            }
            WM_NCMOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: me,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut t);
                hot(true);
                DefWindowProcW(me, msg, wp, lp)
            }
            WM_NCMOUSELEAVE => {
                hot(false);
                DOWN.store(false, Ordering::Relaxed);
                DefWindowProcW(me, msg, wp, lp)
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
                DOWN.store(true, Ordering::Relaxed);
                LRESULT(0)
            }
            WM_NCLBUTTONUP => {
                if DOWN.swap(false, Ordering::Relaxed) {
                    let _ = ShowWindowAsync(
                        parent,
                        if IsZoomed(parent).as_bool() {
                            SW_RESTORE
                        } else {
                            SW_MAXIMIZE
                        },
                    );
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(me, msg, wp, lp),
        }
    }
}
