//! Controller bridge: a Steam Input style keyboard and mouse fallback for
//! games that have no native controller support.
//!
//! It polls XInput and injects keyboard and mouse input with Win32
//! `SendInput` only when EZF is not the foreground window. The mapping is a
//! fixed "gamepad as keyboard + mouse" template:
//!
//! - Left stick / D-pad: WASD / arrow keys
//! - Right stick: relative mouse look
//! - RT / LT: left / right mouse button
//! - A Space, B Left Shift, X E, Y R, LB Q, RB F, Back Tab, Start Escape
//!
//! No extra crates are needed: XInput is loaded at run time.

use ezf_core::model::{BridgeProfile, KeyOutput, OutputMode, PadInput};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;

/// Setting key: "off" (default) or "kbm".
pub const SETTING_CONTROLLER_BRIDGE: &str = "controller_bridge";

/// Setting key: profile id used when a game has no profile of its own.
pub const SETTING_DEFAULT_BRIDGE_PROFILE: &str = "controller_bridge_default_profile";

/// Setting key: "global" (default) or "always". Only games set to Default
/// use this choice.
pub const SETTING_BRIDGE_DEFAULT_MODE: &str = "controller_bridge_default_mode";

/// Pad-to-output map the bridge thread reads. Built from a saved profile.
#[derive(Debug, Clone, PartialEq)]
pub struct Bindings {
    pub outputs: Vec<(PadInput, KeyOutput)>,
    pub output_mode: OutputMode,
    pub deadzone: f32,
    pub sensitivity: f32,
}

impl Bindings {
    /// The built-in keyboard-and-mouse mapping.
    pub fn builtin() -> Self {
        Self {
            outputs: BridgeProfile::builtin_bindings(),
            output_mode: OutputMode::KeyboardMouse,
            deadzone: 0.25,
            sensitivity: 1.0,
        }
    }

    pub fn from_profile(profile: &BridgeProfile) -> Self {
        Self {
            outputs: profile.bindings.clone(),
            output_mode: profile.output_mode,
            deadzone: profile.deadzone,
            sensitivity: profile.sensitivity,
        }
    }

    /// Output for one pad input. Missing bindings send nothing.
    pub fn output(&self, input: PadInput) -> KeyOutput {
        self.outputs
            .iter()
            .find(|(pad, _)| *pad == input)
            .map(|(_, out)| *out)
            .unwrap_or(KeyOutput::None)
    }

    /// True when the profile sends a virtual Xbox 360 pad.
    pub fn uses_virtual_pad(&self) -> bool {
        self.output_mode == OutputMode::VirtualPad
    }

    /// True when any right-stick direction moves the mouse.
    pub fn has_mouse_look(&self) -> bool {
        [
            PadInput::RStickUp,
            PadInput::RStickDown,
            PadInput::RStickLeft,
            PadInput::RStickRight,
        ]
        .iter()
        .any(|p| self.output(*p) == KeyOutput::MouseLook)
    }
}

/// Shared state between the app and the bridge thread.
struct Shared {
    /// The user's global bridge switch.
    global: AtomicBool,
    /// Switch in force now (the global one when idle, the per-game one while
    /// a launched game is tracked).
    enabled: AtomicBool,
    /// A launched game is being tracked.
    tracking: AtomicBool,
    /// The tracked game process is running.
    active: AtomicBool,
    bindings: RwLock<Arc<Bindings>>,
    idle: RwLock<Arc<Bindings>>,
    /// Set on app close so the bridge thread releases the pad and stops.
    stop: AtomicBool,
}

/// Handle for the background bridge. The worker thread owns it and is the
/// only code that changes bridge state.
pub struct ControllerBridge {
    shared: Arc<Shared>,
    thread: std::sync::Mutex<Option<thread::JoinHandle<()>>>,
}

fn new_shared(enabled: bool, idle: Bindings) -> Arc<Shared> {
    Arc::new(Shared {
        global: AtomicBool::new(enabled),
        enabled: AtomicBool::new(enabled),
        tracking: AtomicBool::new(false),
        active: AtomicBool::new(false),
        bindings: RwLock::new(Arc::new(idle.clone())),
        idle: RwLock::new(Arc::new(idle)),
        stop: AtomicBool::new(false),
    })
}

impl ControllerBridge {
    /// Start the bridge thread. `enabled` is the saved global setting and
    /// `idle` is the default profile used when no game is tracked.
    pub fn start(enabled: bool, idle: Bindings) -> Self {
        let shared = new_shared(enabled, idle);
        let thread_shared = shared.clone();
        #[cfg(windows)]
        let thread = thread::Builder::new()
            .name("ezf-controller-bridge".into())
            .spawn(move || win::run(thread_shared))
            .ok();
        #[cfg(not(windows))]
        let thread = {
            let _ = thread_shared;
            None
        };
        Self {
            shared,
            thread: std::sync::Mutex::new(thread),
        }
    }

    /// Stop the bridge thread and wait for it to release keys and any
    /// virtual pad. Called on app close.
    pub fn shutdown(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.tracking.store(false, Ordering::SeqCst);
        self.shared.active.store(false, Ordering::SeqCst);
        let handle = self.thread.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }

    /// The global switch changed in Settings.
    pub fn set_enabled(&self, on: bool) {
        self.shared.global.store(on, Ordering::SeqCst);
        if !self.shared.tracking.load(Ordering::SeqCst) {
            self.shared.enabled.store(on, Ordering::SeqCst);
        }
    }

    /// A tracked game starts: apply the per-game decision and profile.
    pub fn begin_session(&self, enabled_for_game: bool, bindings: Bindings) {
        self.shared.tracking.store(true, Ordering::SeqCst);
        self.shared.active.store(false, Ordering::SeqCst);
        self.shared.enabled.store(enabled_for_game, Ordering::SeqCst);
        if let Ok(mut guard) = self.shared.bindings.write() {
            *guard = Arc::new(bindings);
        }
    }

    /// The game process was seen (`true`) or is not there yet (`false`).
    pub fn set_game_active(&self, on: bool) {
        self.shared.active.store(on, Ordering::SeqCst);
    }

    /// The tracked game ended: use the global switch and default profile again.
    pub fn end_session(&self) {
        self.shared.tracking.store(false, Ordering::SeqCst);
        self.shared.active.store(false, Ordering::SeqCst);
        self.shared
            .enabled
            .store(self.shared.global.load(Ordering::SeqCst), Ordering::SeqCst);
        let idle = self.shared.idle.read().map(|g| g.clone()).ok();
        if let (Some(idle), Ok(mut current)) = (idle, self.shared.bindings.write()) {
            *current = idle;
        }
    }

    /// The default profile changed in Settings.
    pub fn set_idle_bindings(&self, bindings: Bindings) {
        let arc = Arc::new(bindings);
        if let Ok(mut idle) = self.shared.idle.write() {
            *idle = arc.clone();
        }
        if !self.shared.tracking.load(Ordering::SeqCst) {
            if let Ok(mut current) = self.shared.bindings.write() {
                *current = arc;
            }
        }
    }
}

#[cfg(test)]
impl ControllerBridge {
    /// A handle with shared state but no background thread, for tests.
    pub(crate) fn detached(enabled: bool, idle: Bindings) -> Self {
        Self {
            shared: new_shared(enabled, idle),
            thread: std::sync::Mutex::new(None),
        }
    }

    /// (tracking, active, enabled) for tests.
    pub(crate) fn test_state(&self) -> (bool, bool, bool) {
        (
            self.shared.tracking.load(Ordering::SeqCst),
            self.shared.active.load(Ordering::SeqCst),
            self.shared.enabled.load(Ordering::SeqCst),
        )
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::collections::HashSet;
    use std::ffi::c_void;

    const ERROR_SUCCESS: u32 = 0;
    const INPUT_KEYBOARD: u32 = 1;
    const INPUT_MOUSE: u32 = 0;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_SCANCODE: u32 = 0x0008;
    const MOUSEEVENTF_MOVE: u32 = 0x0001;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
    const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;

    /// XInput button bits for each pad button.
    const PAD_BUTTONS: &[(PadInput, u16)] = &[
        (PadInput::DpadUp, 0x0001),
        (PadInput::DpadDown, 0x0002),
        (PadInput::DpadLeft, 0x0004),
        (PadInput::DpadRight, 0x0008),
        (PadInput::Start, 0x0010),
        (PadInput::Back, 0x0020),
        (PadInput::LB, 0x0100),
        (PadInput::RB, 0x0200),
        (PadInput::A, 0x1000),
        (PadInput::B, 0x2000),
        (PadInput::X, 0x4000),
        (PadInput::Y, 0x8000),
    ];

    const STICK_ON: f32 = 0.38;
    const LOOK_ON: f32 = 0.18;
    const TRIGGER_ON: u8 = 128;
    const TRIGGER_OFF: u8 = 96;

    /// ViGEmClient XUSB_REPORT (12 bytes on Windows).
    #[repr(C)]
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    struct XusbReport {
        buttons: u16,
        left_trigger: u8,
        right_trigger: u8,
        thumb_lx: i16,
        thumb_ly: i16,
        thumb_rx: i16,
        thumb_ry: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct XInputGamepad {
        buttons: u16,
        left_trigger: u8,
        right_trigger: u8,
        thumb_lx: i16,
        thumb_ly: i16,
        thumb_rx: i16,
        thumb_ry: i16,
    }

    #[repr(C)]
    struct XInputState {
        packet_number: u32,
        gamepad: XInputGamepad,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        flags: u32,
        time: u32,
        extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeyboardInput {
        vk: u16,
        scan: u16,
        flags: u32,
        time: u32,
        extra_info: usize,
    }

    #[repr(C)]
    union InputUnion {
        mi: MouseInput,
        ki: KeyboardInput,
    }

    #[repr(C)]
    struct Input {
        kind: u32,
        data: InputUnion,
    }

    type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendInput(count: u32, inputs: *const Input, size: i32) -> u32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn MapVirtualKeyW(code: u32, map_type: u32) -> u32;
    }

    unsafe fn load_xinput() -> Option<XInputGetStateFn> {
        for dll in ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"] {
            let wide: Vec<u16> = dll.encode_utf16().chain(std::iter::once(0)).collect();
            let module = unsafe { LoadLibraryW(wide.as_ptr()) };
            if module.is_null() {
                continue;
            }
            let proc = unsafe { GetProcAddress(module, b"XInputGetState\0".as_ptr()) };
            if !proc.is_null() {
                let func: XInputGetStateFn = unsafe { std::mem::transmute(proc) };
                return Some(func);
            }
        }
        None
    }

    fn axis(v: i16) -> f32 {
        (v as f32 / 32767.0).clamp(-1.0, 1.0)
    }

    fn trim_deadzone(v: f32, deadzone: f32) -> f32 {
        if v.abs() < deadzone {
            0.0
        } else if v > 0.0 {
            (v - deadzone) / (1.0 - deadzone)
        } else {
            (v + deadzone) / (1.0 - deadzone)
        }
    }

    /// Keyboard keys the gamepad state asks for. Pure and testable.
    fn desired_keys(pad: &XInputGamepad, bindings: &Bindings) -> HashSet<u16> {
        let mut keys = HashSet::new();
        let mut push = |input: PadInput| {
            if let KeyOutput::Key(vk) = bindings.output(input) {
                keys.insert(vk);
            }
        };
        for (input, bit) in PAD_BUTTONS {
            if pad.buttons & bit != 0 {
                push(*input);
            }
        }
        if pad.left_trigger >= TRIGGER_ON {
            push(PadInput::LT);
        }
        if pad.right_trigger >= TRIGGER_ON {
            push(PadInput::RT);
        }
        let lx = axis(pad.thumb_lx);
        let ly = axis(pad.thumb_ly);
        if lx <= -STICK_ON {
            push(PadInput::LStickLeft);
        }
        if lx >= STICK_ON {
            push(PadInput::LStickRight);
        }
        if ly >= STICK_ON {
            push(PadInput::LStickUp);
        }
        if ly <= -STICK_ON {
            push(PadInput::LStickDown);
        }
        let rx = axis(pad.thumb_rx);
        let ry = axis(pad.thumb_ry);
        if rx <= -STICK_ON {
            push(PadInput::RStickLeft);
        }
        if rx >= STICK_ON {
            push(PadInput::RStickRight);
        }
        if ry >= STICK_ON {
            push(PadInput::RStickUp);
        }
        if ry <= -STICK_ON {
            push(PadInput::RStickDown);
        }
        keys
    }

    /// True when the thread should send input right now: the switch is on and
    /// either no launched game is tracked or that game is running.
    fn should_inject(shared: &Shared) -> bool {
        let enabled = shared.enabled.load(Ordering::SeqCst);
        let tracking = shared.tracking.load(Ordering::SeqCst);
        let active = shared.active.load(Ordering::SeqCst);
        enabled && (!tracking || active)
    }

    /// The virtual pad only works while a tracked game runs (the current
    /// rule: no injection while EZF is in front, and only for a tracked game).
    fn should_inject_virtual(shared: &Shared) -> bool {
        shared.enabled.load(Ordering::SeqCst)
            && shared.tracking.load(Ordering::SeqCst)
            && shared.active.load(Ordering::SeqCst)
    }

    /// Map a real XInput pad state to a virtual Xbox 360 report. Pure.
    fn virtual_report(pad: &XInputGamepad, bindings: &Bindings) -> XusbReport {
        let deadzone = bindings.deadzone.clamp(0.0, 0.9);
        let sensitivity = bindings.sensitivity.clamp(0.1, 3.0);
        let scale = |v: i16| -> i16 {
            (trim_deadzone(axis(v), deadzone) * sensitivity * 32767.0)
                .clamp(-32768.0, 32767.0)
                .round() as i16
        };
        XusbReport {
            buttons: pad.buttons,
            left_trigger: pad.left_trigger,
            right_trigger: pad.right_trigger,
            thumb_lx: scale(pad.thumb_lx),
            thumb_ly: scale(pad.thumb_ly),
            thumb_rx: scale(pad.thumb_rx),
            thumb_ry: scale(pad.thumb_ry),
        }
    }

    type VigemAlloc = unsafe extern "system" fn() -> *mut c_void;
    type VigemFn = unsafe extern "system" fn(*mut c_void);
    type VigemDisconnect = unsafe extern "system" fn(*mut c_void);
    type VigemConnect = unsafe extern "system" fn(*mut c_void) -> u32;
    type VigemTargetAlloc = unsafe extern "system" fn() -> *mut c_void;
    type VigemTargetAdd =
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> u32;
    type VigemTargetRemove =
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> u32;
    type VigemTargetUpdate = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        XusbReport,
    ) -> u32;

    struct VigemApi {
        module: *mut c_void,
        alloc: VigemAlloc,
        free: VigemFn,
        connect: VigemConnect,
        disconnect: VigemDisconnect,
        target_x360_alloc: VigemTargetAlloc,
        target_free: VigemFn,
        target_add: VigemTargetAdd,
        target_remove: VigemTargetRemove,
        target_x360_update: VigemTargetUpdate,
    }

    fn vigem_missing_reason() -> String {
        "ViGEmBus is not installed: ViGEmClient.dll was not found. Install ViGEmBus from its project page and restart EZF.".into()
    }

    fn load_vigem_api() -> Result<VigemApi, String> {
        let wide: Vec<u16> = "ViGEmClient.dll"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            return Err(vigem_missing_reason());
        }
        unsafe fn proc<T: Copy>(module: *mut c_void, name: &[u8]) -> Result<T, String> {
            let raw = unsafe { GetProcAddress(module, name.as_ptr()) };
            if raw.is_null() {
                return Err("ViGEmClient.dll is missing a function. Install ViGEmBus from its project page and restart EZF.".into());
            }
            Ok(unsafe { std::mem::transmute_copy(&raw) })
        }
        let api = unsafe {
            let alloc = proc(module, b"vigem_alloc\0")?;
            let free = proc(module, b"vigem_free\0")?;
            let connect = proc(module, b"vigem_connect\0")?;
            let disconnect = proc(module, b"vigem_disconnect\0")?;
            let target_x360_alloc = proc(module, b"vigem_target_x360_alloc\0")?;
            let target_free = proc(module, b"vigem_target_free\0")?;
            let target_add = proc(module, b"vigem_target_add\0")?;
            let target_remove = proc(module, b"vigem_target_remove\0")?;
            let target_x360_update = proc(module, b"vigem_target_x360_update\0")?;
            VigemApi {
                module,
                alloc,
                free,
                connect,
                disconnect,
                target_x360_alloc,
                target_free,
                target_add,
                target_remove,
                target_x360_update,
            }
        };
        Ok(api)
    }

    struct VigemPad {
        api: VigemApi,
        client: *mut c_void,
        target: *mut c_void,
    }

    impl VigemPad {
        fn open() -> Result<Self, String> {
            let api = load_vigem_api()?;
            unsafe {
                let client = (api.alloc)();
                if client.is_null() {
                    return Err("ViGEm could not allocate a client. Restart EZF.".into());
                }
                let code = (api.connect)(client);
                if code != 0 {
                    (api.free)(client);
                    return Err(format!(
                        "ViGEm could not connect (code {code}). Install ViGEmBus from its project page and restart EZF."
                    ));
                }
                let target = (api.target_x360_alloc)();
                if target.is_null() {
                    (api.disconnect)(client);
                    (api.free)(client);
                    return Err("ViGEm could not create a virtual pad. Restart EZF.".into());
                }
                let code = (api.target_add)(client, target);
                if code != 0 {
                    (api.target_free)(target);
                    (api.disconnect)(client);
                    (api.free)(client);
                    return Err(format!(
                        "ViGEm could not plug in the virtual pad (code {code}). Restart EZF."
                    ));
                }
                Ok(Self { api, client, target })
            }
        }

        fn update(&self, report: XusbReport) -> Result<(), String> {
            let code = unsafe { (self.api.target_x360_update)(self.client, self.target, report) };
            if code != 0 {
                Err(format!("ViGEm virtual pad update failed (code {code})"))
            } else {
                Ok(())
            }
        }
    }

    impl Drop for VigemPad {
        fn drop(&mut self) {
            unsafe {
                let _ = (self.api.target_x360_update)(
                    self.client,
                    self.target,
                    XusbReport::default(),
                );
                let _ = (self.api.target_remove)(self.client, self.target);
                (self.api.target_free)(self.target);
                (self.api.disconnect)(self.client);
                (self.api.free)(self.client);
                let _ = self.api.module;
            }
        }
    }

    pub(super) fn vigem_status() -> Result<(), String> {
        load_vigem_api().map(|_| ())
    }

    /// True while gamepad A is held on an XInput pad.
    pub(super) fn a_held() -> bool {
        let Some(get) = (unsafe { load_xinput() }) else {
            return false;
        };
        let Some(pad) = poll_xinput(get) else {
            return false;
        };
        pad.buttons & 0x1000 != 0
    }

    fn send(input: Input) {
        unsafe {
            SendInput(1, &input, std::mem::size_of::<Input>() as i32);
        }
    }

    fn key_input(vk: u16, down: bool) -> Input {
        let scan = unsafe { MapVirtualKeyW(vk as u32, 0) as u16 };
        let use_scan = scan != 0;
        let mut flags = 0u32;
        if use_scan {
            flags |= KEYEVENTF_SCANCODE;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        Input {
            kind: INPUT_KEYBOARD,
            data: InputUnion {
                ki: KeyboardInput {
                    vk: if use_scan { 0 } else { vk },
                    scan,
                    flags,
                    time: 0,
                    extra_info: 0,
                },
            },
        }
    }

    fn mouse_button(right: bool, down: bool) -> Input {
        let flag = match (right, down) {
            (false, true) => MOUSEEVENTF_LEFTDOWN,
            (false, false) => MOUSEEVENTF_LEFTUP,
            (true, true) => MOUSEEVENTF_RIGHTDOWN,
            (true, false) => MOUSEEVENTF_RIGHTUP,
        };
        Input {
            kind: INPUT_MOUSE,
            data: InputUnion {
                mi: MouseInput {
                    dx: 0,
                    dy: 0,
                    mouse_data: 0,
                    flags: flag,
                    time: 0,
                    extra_info: 0,
                },
            },
        }
    }

    fn mouse_move(dx: i32, dy: i32) -> Input {
        Input {
            kind: INPUT_MOUSE,
            data: InputUnion {
                mi: MouseInput {
                    dx,
                    dy,
                    mouse_data: 0,
                    flags: MOUSEEVENTF_MOVE,
                    time: 0,
                    extra_info: 0,
                },
            },
        }
    }

    fn foreground_is_self() -> bool {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            pid == std::process::id()
        }
    }

    /// True while Back and Start are both held on an XInput pad.
    pub(super) fn held_start_back() -> (bool, bool) {
        let Some(get) = (unsafe { load_xinput() }) else {
            return (false, false);
        };
        let Some(pad) = poll_xinput(get) else {
            return (false, false);
        };
        // XInput: Start = 0x0010, Back = 0x0020.
        (pad.buttons & 0x0020 != 0, pad.buttons & 0x0010 != 0)
    }

    fn poll_xinput(get: XInputGetStateFn) -> Option<XInputGamepad> {
        let mut merged = XInputGamepad::default();
        let mut any = false;
        for slot in 0..4u32 {
            let mut state: XInputState = unsafe { std::mem::zeroed() };
            let result = unsafe { get(slot, &mut state) };
            if result != ERROR_SUCCESS {
                continue;
            }
            any = true;
            let g = state.gamepad;
            merged.buttons |= g.buttons;
            merged.left_trigger = merged.left_trigger.max(g.left_trigger);
            merged.right_trigger = merged.right_trigger.max(g.right_trigger);
            for (dst, src) in [
                (&mut merged.thumb_lx, g.thumb_lx),
                (&mut merged.thumb_ly, g.thumb_ly),
                (&mut merged.thumb_rx, g.thumb_rx),
                (&mut merged.thumb_ry, g.thumb_ry),
            ] {
                if src.unsigned_abs() > dst.unsigned_abs() {
                    *dst = src;
                }
            }
        }
        any.then_some(merged)
    }

    struct Injected {
        keys: HashSet<u16>,
        left: bool,
        right: bool,
    }

    impl Injected {
        fn release(&mut self) {
            for key in self.keys.drain() {
                send(key_input(key, false));
            }
            if self.left {
                send(mouse_button(false, false));
                self.left = false;
            }
            if self.right {
                send(mouse_button(true, false));
                self.right = false;
            }
        }
    }

    pub fn run(shared: Arc<Shared>) {
        let Some(get) = (unsafe { load_xinput() }) else {
            return;
        };
        let mut injected = Injected {
            keys: HashSet::new(),
            left: false,
            right: false,
        };
        let mut virtual_pad: Option<VigemPad> = None;
        let mut vigem_error_logged = false;
        loop {
            if shared.stop.load(Ordering::SeqCst) {
                injected.release();
                break;
            }
            let bindings = shared
                .bindings
                .read()
                .map(|b| b.clone())
                .unwrap_or_else(|_| Arc::new(Bindings::builtin()));
            if bindings.uses_virtual_pad() {
                // Virtual pad mode: no keyboard or mouse injection.
                injected.release();
                if !should_inject_virtual(&shared) || foreground_is_self() {
                    // Releasing on exit / app close / EZF in front unplugs the pad.
                    if virtual_pad.take().is_some() {
                        ezf_core::log::push("bridge", "virtual pad released");
                    }
                    thread::sleep(std::time::Duration::from_millis(30));
                    continue;
                }
                if virtual_pad.is_none() {
                    match VigemPad::open() {
                        Ok(pad) => {
                            vigem_error_logged = false;
                            ezf_core::log::push("bridge", "virtual pad connected");
                            virtual_pad = Some(pad);
                        }
                        Err(e) => {
                            if !vigem_error_logged {
                                vigem_error_logged = true;
                                ezf_core::log::push("bridge", &e);
                            }
                            thread::sleep(std::time::Duration::from_millis(250));
                            continue;
                        }
                    }
                }
                let pad = poll_xinput(get).unwrap_or_default();
                let report = virtual_report(&pad, &bindings);
                if let Some(active) = virtual_pad.as_ref() {
                    if let Err(e) = active.update(report) {
                        ezf_core::log::push("bridge", &e);
                        virtual_pad = None;
                    }
                }
                thread::sleep(std::time::Duration::from_millis(8));
                continue;
            }
            if virtual_pad.take().is_some() {
                ezf_core::log::push("bridge", "virtual pad released");
            }
            if !should_inject(&shared) {
                injected.release();
                thread::sleep(std::time::Duration::from_millis(30));
                continue;
            }
            if foreground_is_self() {
                // The gamepad drives EZF itself while EZF is in front.
                injected.release();
                thread::sleep(std::time::Duration::from_millis(12));
                continue;
            }
            let pad = poll_xinput(get).unwrap_or_default();
            let desired = desired_keys(&pad, &bindings);

            for key in desired.difference(&injected.keys) {
                send(key_input(*key, true));
            }
            let stale: Vec<u16> = injected
                .keys
                .iter()
                .copied()
                .filter(|k| !desired.contains(k))
                .collect();
            for key in stale {
                send(key_input(key, false));
                injected.keys.remove(&key);
            }
            injected.keys.extend(desired);

            // Triggers: RT = left click, LT = right click, with hysteresis.
            // A trigger bound to a key is sent by desired_keys instead.
            if matches!(bindings.output(PadInput::RT), KeyOutput::MouseLeft) {
                let left_down = if injected.left {
                    pad.right_trigger > TRIGGER_OFF
                } else {
                    pad.right_trigger >= TRIGGER_ON
                };
                if left_down != injected.left {
                    send(mouse_button(false, left_down));
                    injected.left = left_down;
                }
            } else if injected.left {
                send(mouse_button(false, false));
                injected.left = false;
            }
            if matches!(bindings.output(PadInput::LT), KeyOutput::MouseRight) {
                let right_down = if injected.right {
                    pad.left_trigger > TRIGGER_OFF
                } else {
                    pad.left_trigger >= TRIGGER_ON
                };
                if right_down != injected.right {
                    send(mouse_button(true, right_down));
                    injected.right = right_down;
                }
            } else if injected.right {
                send(mouse_button(true, false));
                injected.right = false;
            }

            // Right stick: relative mouse look when the profile says so.
            if bindings.has_mouse_look() {
                let rx = trim_deadzone(axis(pad.thumb_rx), LOOK_ON);
                let ry = trim_deadzone(axis(pad.thumb_ry), LOOK_ON);
                if rx != 0.0 || ry != 0.0 {
                    // ~125 Hz polling; scale to a comfortable desktop mouse speed.
                    let dx = (rx * 14.0).round() as i32;
                    let dy = (ry * 14.0).round() as i32;
                    if dx != 0 || dy != 0 {
                        send(mouse_move(dx, dy));
                    }
                }
            }
            thread::sleep(std::time::Duration::from_millis(8));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn buttons_and_sticks_map_to_keys() {
            let bindings = Bindings::builtin();
            let pad = XInputGamepad {
                buttons: 0x1000 | 0x2000 | 0x0001,
                ..Default::default()
            };
            let keys = desired_keys(&pad, &bindings);
            assert!(keys.contains(&0x20), "A maps to Space");
            assert!(keys.contains(&0xA0), "B maps to Left Shift");
            assert!(keys.contains(&0x26), "D-pad up maps to Up");
            assert!(!keys.contains(&0x28));

            let pad = XInputGamepad {
                thumb_lx: i16::MIN,
                thumb_ly: i16::MAX,
                ..Default::default()
            };
            let keys = desired_keys(&pad, &bindings);
            assert!(keys.contains(&0x41), "left stick left maps to A");
            assert!(!keys.contains(&0x44));
            assert!(keys.contains(&0x57), "left stick up maps to W");
            assert!(!keys.contains(&0x53));
        }

        #[test]
        fn deadzone_ignores_small_stick_drift() {
            let pad = XInputGamepad {
                thumb_lx: 3000,
                thumb_ly: -3000,
                ..Default::default()
            };
            assert!(desired_keys(&pad, &Bindings::builtin()).is_empty());
        }

        #[test]
        fn custom_bindings_change_the_result() {
            let mut profile = BridgeProfile::builtin_default();
            profile.set_output(PadInput::A, KeyOutput::MouseLeft);
            profile.set_output(PadInput::B, KeyOutput::None);
            profile.set_output(PadInput::LStickUp, KeyOutput::Key(0x0D));
            let bindings = Bindings::from_profile(&profile);

            // A now sends no key (it is a mouse button), B sends nothing.
            let pad = XInputGamepad {
                buttons: 0x1000 | 0x2000,
                ..Default::default()
            };
            assert!(desired_keys(&pad, &bindings).is_empty());

            // The left stick now presses Enter instead of W.
            let pad = XInputGamepad {
                thumb_ly: i16::MAX,
                ..Default::default()
            };
            let keys = desired_keys(&pad, &bindings);
            assert!(keys.contains(&0x0D));
            assert!(!keys.contains(&0x57));
        }

        #[test]
        fn session_state_controls_injection() {
            let shared = Shared {
                global: AtomicBool::new(true),
                enabled: AtomicBool::new(true),
                tracking: AtomicBool::new(false),
                active: AtomicBool::new(false),
                bindings: RwLock::new(Arc::new(Bindings::builtin())),
                idle: RwLock::new(Arc::new(Bindings::builtin())),
                stop: AtomicBool::new(false),
            };
            assert!(should_inject(&shared), "idle with the switch on");
            shared.tracking.store(true, Ordering::SeqCst);
            assert!(!should_inject(&shared), "tracked game not running yet");
            shared.active.store(true, Ordering::SeqCst);
            assert!(should_inject(&shared), "tracked game running");
            shared.enabled.store(false, Ordering::SeqCst);
            assert!(!should_inject(&shared), "off for this game");
        }

        #[test]
        fn virtual_pad_mapping_uses_deadzone_and_sensitivity() {
            let mut bindings = Bindings::builtin();
            bindings.deadzone = 0.25;
            bindings.sensitivity = 1.0;
            let pad = XInputGamepad {
                buttons: 0x1000 | 0x0001,
                left_trigger: 200,
                right_trigger: 50,
                thumb_lx: i16::MAX,
                thumb_ly: 8000,
                thumb_rx: i16::MIN,
                thumb_ry: -4000,
            };
            let report = virtual_report(&pad, &bindings);
            assert_eq!(report.buttons, 0x1001);
            assert_eq!(report.left_trigger, 200);
            assert_eq!(report.right_trigger, 50);
            assert_eq!(report.thumb_lx, i16::MAX);
            // 8000/32767 = 0.244 < 0.25 deadzone: stick rests at zero.
            assert_eq!(report.thumb_ly, 0);
            assert_eq!(report.thumb_rx, i16::MIN + 1);
            // -4000/32767 is inside the deadzone.
            assert_eq!(report.thumb_ry, 0);

            // Sensitivity scales the stick after the deadzone.
            bindings.sensitivity = 2.0;
            let half = XInputGamepad {
                thumb_lx: 16384,
                ..Default::default()
            };
            let report = virtual_report(&half, &bindings);
            assert!(report.thumb_lx > 20000, "sensitivity doubles the stick value");
        }

        #[test]
        fn xusb_report_has_the_vigem_size() {
            assert_eq!(std::mem::size_of::<XusbReport>(), 12);
        }

        #[test]
        fn input_struct_sizes_match_win32() {
            #[cfg(target_pointer_width = "64")]
            {
                assert_eq!(std::mem::size_of::<Input>(), 40);
            }
            #[cfg(target_pointer_width = "32")]
            {
                assert_eq!(std::mem::size_of::<Input>(), 28);
            }
        }
    }
}

/// (Back held, Start held) on an XInput pad, for the kiosk exit combo.
pub fn held_start_back() -> (bool, bool) {
    #[cfg(windows)]
    {
        win::held_start_back()
    }
    #[cfg(not(windows))]
    {
        (false, false)
    }
}

/// True while gamepad A is held on an XInput pad (long-press quick menu).
pub fn xinput_a_held() -> bool {
    #[cfg(windows)]
    {
        win::a_held()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Ok when ViGEmClient.dll is present; otherwise the reason to show in
/// Settings. No driver is installed by EZF.
pub fn virtual_pad_status() -> Result<(), String> {
    #[cfg(windows)]
    {
        win::vigem_status()
    }
    #[cfg(not(windows))]
    {
        Err("Virtual pad is only supported on Windows. Install ViGEmBus from its project page and restart EZF.".into())
    }
}
