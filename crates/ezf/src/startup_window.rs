//! Flash-free minimized start for a Windows startup launch (`--startup`).
//!
//! eframe shows the window after drawing the first frame and only then applies
//! `Minimized(true)`, with a buffer swap (one screen refresh) in between. A
//! fullscreen window would flash for a frame at sign-in. This subclasses the
//! window for those first two shows so it appears minimized instead, then
//! hands the window back to winit.

/// Arm the first-show hook on the EZF window. Returns false when the window
/// was not found or the hook could not be set (the normal minimize command
/// still runs in that case).
pub fn arm_minimize_on_first_show() -> bool {
    imp::arm()
}

/// Put back the original window procedure if the hook is still set.
pub fn disarm_minimize_on_first_show() {
    imp::disarm();
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};

    type Hwnd = *mut c_void;
    type Lresult = isize;

    const WM_WINDOWPOSCHANGING: u32 = 0x0046;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const GWLP_WNDPROC: i32 = -4;
    const SW_MINIMIZE: i32 = 6;

    #[repr(C)]
    struct WindowPos {
        hwnd: Hwnd,
        insert_after: Hwnd,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    }

    static OLD_PROC: AtomicIsize = AtomicIsize::new(0);
    static SHOWS_SEEN: AtomicUsize = AtomicUsize::new(0);
    static INSIDE: AtomicBool = AtomicBool::new(false);

    unsafe extern "system" {
        fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
        fn CallWindowProcW(
            proc: isize,
            hwnd: Hwnd,
            msg: u32,
            wparam: usize,
            lparam: Lresult,
        ) -> Lresult;
        fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
        fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn ezf_window() -> Hwnd {
        let title = wide("EZF");
        unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) }
    }

    /// Window procedure that turns the first two normal shows (eframe's first
    /// frame show and winit's show before its minimize) into a minimized show.
    unsafe extern "system" fn hook(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: Lresult,
    ) -> Lresult {
        let old = OLD_PROC.load(Ordering::SeqCst);
        if old == 0 {
            return 0;
        }
        if msg == WM_WINDOWPOSCHANGING && !INSIDE.load(Ordering::SeqCst) && lparam != 0 {
            let pos = lparam as *mut WindowPos;
            // SAFETY: WM_WINDOWPOSCHANGING lParam is a WINDOWPOS pointer.
            if !pos.is_null() && (unsafe { (*pos).flags } & SWP_SHOWWINDOW) != 0 {
                let seen = SHOWS_SEEN.fetch_add(1, Ordering::SeqCst);
                if seen <= 1 {
                    // Do not show the window normally: show it minimized instead.
                    unsafe {
                        (*pos).flags &= !SWP_SHOWWINDOW;
                    }
                    let result = unsafe { CallWindowProcW(old, hwnd, msg, wparam, lparam) };
                    INSIDE.store(true, Ordering::SeqCst);
                    unsafe {
                        ShowWindow(hwnd, SW_MINIMIZE);
                    }
                    INSIDE.store(false, Ordering::SeqCst);
                    if seen == 1 {
                        // Both shows handled: give the window back to winit.
                        unsafe {
                            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, old);
                        }
                        OLD_PROC.store(0, Ordering::SeqCst);
                    }
                    return result;
                }
            }
        }
        unsafe { CallWindowProcW(old, hwnd, msg, wparam, lparam) }
    }

    pub fn arm() -> bool {
        let hwnd = ezf_window();
        if hwnd.is_null() {
            return false;
        }
        unsafe {
            let old = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            if old == 0 {
                return false;
            }
            OLD_PROC.store(old, Ordering::SeqCst);
            SHOWS_SEEN.store(0, Ordering::SeqCst);
            let previous = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook as *const () as isize);
            if previous == 0 {
                OLD_PROC.store(0, Ordering::SeqCst);
                return false;
            }
            OLD_PROC.store(previous, Ordering::SeqCst);
        }
        true
    }

    pub fn disarm() {
        let old = OLD_PROC.swap(0, Ordering::SeqCst);
        if old == 0 {
            return;
        }
        let hwnd = ezf_window();
        if !hwnd.is_null() {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, old);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn arm() -> bool {
        false
    }

    pub fn disarm() {}
}
