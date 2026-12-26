//! One EZF window per Windows session: a named mutex stops a second copy
//! and brings the running window to the front instead.

/// Keeps the single-instance claim alive for as long as the app runs.
pub struct InstanceGuard {
    #[cfg(windows)]
    handle: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            win::CloseHandle(self.handle);
        }
    }
}

#[cfg(not(windows))]
impl Drop for InstanceGuard {
    fn drop(&mut self) {}
}

/// Claim the EZF instance for this Windows session. Returns `None` when
/// another copy already holds it.
pub fn claim() -> Option<InstanceGuard> {
    claim_named(INSTANCE_MUTEX)
}

#[cfg(windows)]
const INSTANCE_MUTEX: &str = "Local\\EZF_SingleInstance_v1";

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn claim_named(name: &str) -> Option<InstanceGuard> {
    let wide = wide(name);
    unsafe {
        win::SetLastError(0);
        let handle = win::CreateMutexW(std::ptr::null(), 0, wide.as_ptr());
        if handle.is_null() {
            return None;
        }
        if win::GetLastError() == win::ERROR_ALREADY_EXISTS {
            win::CloseHandle(handle);
            return None;
        }
        Some(InstanceGuard { handle })
    }
}

#[cfg(not(windows))]
fn claim_named(_name: &str) -> Option<InstanceGuard> {
    Some(InstanceGuard {})
}

/// Bring the running EZF window back to the front. The window can take a
/// moment to exist after a second copy starts, so retry for one second.
/// A minimized window is restored first.
pub fn focus_running() {
    #[cfg(windows)]
    {
        // Find the window by its title, so a change in winit's private window
        // class name cannot break the focus.
        let title = wide("EZF");
        for _ in 0..20 {
            unsafe {
                let hwnd = win::FindWindowW(std::ptr::null(), title.as_ptr());
                if !hwnd.is_null() {
                    if win::IsIconic(hwnd) != 0 {
                        win::ShowWindow(hwnd, win::SW_RESTORE);
                    }
                    if win::SetForegroundWindow(hwnd) == 0 {
                        win::SwitchToThisWindow(hwnd, 1);
                    }
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = ();
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    pub type Handle = *mut c_void;
    pub type Hwnd = *mut c_void;
    pub const ERROR_ALREADY_EXISTS: u32 = 183;
    pub const SW_RESTORE: i32 = 9;

    unsafe extern "system" {
        pub fn CreateMutexW(
            attributes: *const c_void,
            owner: i32,
            name: *const u16,
        ) -> Handle;
        pub fn CloseHandle(handle: Handle) -> i32;
        pub fn GetLastError() -> u32;
        pub fn SetLastError(error: u32);
        pub fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
        pub fn IsIconic(hwnd: Hwnd) -> i32;
        pub fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
        pub fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        pub fn SwitchToThisWindow(hwnd: Hwnd, alt_tab: i32);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// A second claim on the same name is refused while the first guard is
    /// alive, and works again after the guard drops.
    #[test]
    fn a_second_claim_is_refused_until_the_first_guard_drops() {
        let name = format!("Local\\EZF_SingleInstance_test_{}", std::process::id());
        let first = claim_named(&name).expect("first claim");
        assert!(claim_named(&name).is_none(), "second claim is refused");
        drop(first);
        let again = claim_named(&name).expect("claim works after the guard drops");
        drop(again);
    }
}
