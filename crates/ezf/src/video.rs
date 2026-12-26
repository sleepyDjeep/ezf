//! Lightweight MP4 loop playback through the system video decoder
//! (Windows Media Foundation). No extra crates and no external player.
//!
//! A worker thread opens the file, asks for RGB32 frames, scales each frame
//! down to a small size, and sends frames through a tiny channel. When the
//! UI falls behind, new frames are dropped instead of queued, so playback
//! stays responsive and memory stays flat. Audio is not decoded.

use eframe::egui::ColorImage;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Largest side kept for a decoded video frame.
pub const MAX_SIDE: u32 = 960;
/// Long clips loop back to the start after this many seconds.
pub const MAX_LOOP_SECS: i64 = 20;
/// Slowest frame interval (fast clips are capped to this).
const MIN_FRAME_MS: u64 = 34;

#[cfg(windows)]
pub fn spawn(
    path: String,
    full: bool,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
) -> std::sync::mpsc::Receiver<ColorImage> {
    use std::sync::mpsc::sync_channel;
    let (tx, rx) = sync_channel::<ColorImage>(2);
    std::thread::spawn(move || {
        impl_win::run(&path, full, &stop, &pause, &tx);
    });
    rx
}

#[cfg(not(windows))]
pub fn spawn(
    _path: String,
    _full: bool,
    _stop: Arc<AtomicBool>,
    _pause: Arc<AtomicBool>,
) -> std::sync::mpsc::Receiver<ColorImage> {
    let (_tx, rx) = std::sync::mpsc::channel::<ColorImage>();
    rx
}

#[cfg(windows)]
mod impl_win {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{SyncSender, TrySendError};
    use std::thread;
    use std::time::Duration;

    type Hr = i32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        d1: u32,
        d2: u16,
        d3: u16,
        d4: [u8; 8],
    }

    const fn guid(v: u128) -> Guid {
        Guid {
            d1: (v >> 96) as u32,
            d2: (v >> 80) as u16,
            d3: (v >> 64) as u16,
            d4: [
                (v >> 56) as u8,
                (v >> 48) as u8,
                (v >> 40) as u8,
                (v >> 32) as u8,
                (v >> 24) as u8,
                (v >> 16) as u8,
                (v >> 8) as u8,
                v as u8,
            ],
        }
    }

    const GUID_NULL: Guid = Guid { d1: 0, d2: 0, d3: 0, d4: [0; 8] };
    const MT_MAJOR_TYPE: Guid = guid(0x48eba18e_f8c9_4687_bf11_0a74c9f96a8f);
    const MT_SUBTYPE: Guid = guid(0xf7e34c9a_42e8_4714_b74b_cb29d72c35e5);
    const MEDIA_TYPE_VIDEO: Guid = guid(0x73646976_0000_0010_8000_00aa00389b71);
    const VIDEO_FORMAT_RGB32: Guid = guid(0x00000016_0000_0010_8000_00aa00389b71);
    const MT_FRAME_SIZE: Guid = guid(0x1652c33d_d6b2_4012_b834_72030849a37d);
    const MT_DEFAULT_STRIDE: Guid = guid(0x644b4e48_1e02_4516_b0eb_c01ca9d49ac6);
    const READER_ENABLE_VIDEO_PROCESSING: Guid =
        guid(0xfb394f3d_ccf1_42ee_bbb3_f9b845d5681d);

    const ALL_STREAMS: u32 = 0xFFFF_FFFE;
    const FIRST_VIDEO_STREAM: u32 = 0xFFFF_FFFC;
    const STREAM_ENDOFSTREAM: u32 = 0x2;
    const MF_VERSION: u32 = 0x0002_0070;
    const MFSTARTUP_LITE: u32 = 1;
    const VT_I8: u16 = 20;

    #[repr(C)]
    struct PropVariant {
        vt: u16,
        r1: u16,
        r2: u16,
        r3: u16,
        value: i64,
        pad: i64,
    }

    #[repr(C)]
    struct IUnknownVtbl {
        query_interface: *const c_void,
        add_ref: *const c_void,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    /// IMFAttributes vtable. Slots after IUnknown (3..=32).
    #[repr(C)]
    struct AttributesVtbl {
        base: IUnknownVtbl,
        get_item: *const c_void,
        get_item_type: *const c_void,
        compare_item: *const c_void,
        compare: *const c_void,
        get_uint32: unsafe extern "system" fn(*mut c_void, *const Guid, *mut u32) -> Hr,
        get_uint64: unsafe extern "system" fn(*mut c_void, *const Guid, *mut u64) -> Hr,
        get_double: *const c_void,
        get_guid: *const c_void,
        get_string_length: *const c_void,
        get_string: *const c_void,
        get_allocated_string: *const c_void,
        get_blob_size: *const c_void,
        get_blob: *const c_void,
        get_allocated_blob: *const c_void,
        get_unknown: *const c_void,
        set_item: *const c_void,
        delete_item: *const c_void,
        delete_all_items: *const c_void,
        set_uint32: unsafe extern "system" fn(*mut c_void, *const Guid, u32) -> Hr,
        set_uint64: *const c_void,
        set_double: *const c_void,
        set_guid: unsafe extern "system" fn(*mut c_void, *const Guid, *const Guid) -> Hr,
        set_string: *const c_void,
        set_blob: *const c_void,
        set_unknown: *const c_void,
        lock_store: *const c_void,
        unlock_store: *const c_void,
        get_count: *const c_void,
        get_item_by_index: *const c_void,
        copy_all_items: *const c_void,
    }

    #[repr(C)]
    struct SampleVtbl {
        base: AttributesVtbl,
        get_sample_flags: *const c_void,
        set_sample_flags: *const c_void,
        get_sample_time: *const c_void,
        set_sample_time: *const c_void,
        get_sample_duration: *const c_void,
        set_sample_duration: *const c_void,
        get_buffer_count: *const c_void,
        get_buffer_by_index: *const c_void,
        convert_to_contiguous_buffer:
            unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hr,
        add_buffer: *const c_void,
        remove_buffer_by_index: *const c_void,
        remove_all_buffers: *const c_void,
        get_total_length: *const c_void,
        copy_to_buffer: *const c_void,
    }

    #[repr(C)]
    struct MediaBufferVtbl {
        base: IUnknownVtbl,
        lock: unsafe extern "system" fn(*mut c_void, *mut *mut u8, *mut u32, *mut u32) -> Hr,
        unlock: unsafe extern "system" fn(*mut c_void) -> Hr,
        get_current_length: *const c_void,
        set_current_length: *const c_void,
        get_max_length: *const c_void,
    }

    #[repr(C)]
    struct SourceReaderVtbl {
        base: IUnknownVtbl,
        get_stream_selection: *const c_void,
        set_stream_selection: unsafe extern "system" fn(*mut c_void, u32, i32) -> Hr,
        get_native_media_type: *const c_void,
        get_current_media_type:
            unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> Hr,
        set_current_media_type:
            unsafe extern "system" fn(*mut c_void, u32, *const u32, *mut c_void) -> Hr,
        set_current_position:
            unsafe extern "system" fn(*mut c_void, *const Guid, *const PropVariant) -> Hr,
        read_sample: unsafe extern "system" fn(
            *mut c_void,
            u32,
            u32,
            *mut u32,
            *mut u32,
            *mut i64,
            *mut *mut c_void,
        ) -> Hr,
        flush: *const c_void,
        get_service_for_stream: *const c_void,
        get_presentation_attribute: *const c_void,
    }

    #[link(name = "mfplat")]
    unsafe extern "system" {
        fn MFStartup(version: u32, flags: u32) -> Hr;
        fn MFShutdown() -> Hr;
        fn MFCreateMediaType(out: *mut *mut c_void) -> Hr;
        fn MFCreateAttributes(out: *mut *mut c_void, size: u32) -> Hr;
    }

    #[link(name = "mfreadwrite")]
    unsafe extern "system" {
        fn MFCreateSourceReaderFromURL(
            url: *const u16,
            attributes: *mut c_void,
            out: *mut *mut c_void,
        ) -> Hr;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> Hr;
        fn CoUninitialize();
    }

    /// Owns one COM interface pointer and releases it on drop.
    struct Com(*mut c_void);

    impl Drop for Com {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = *(self.0 as *mut *const IUnknownVtbl);
                    ((*vtbl).release)(self.0);
                }
            }
        }
    }

    unsafe fn attrs_vtbl(obj: *mut c_void) -> *const AttributesVtbl {
        unsafe { *(obj as *mut *const AttributesVtbl) }
    }

    unsafe fn set_uint32(obj: *mut c_void, key: &Guid, value: u32) -> Hr {
        unsafe { ((*attrs_vtbl(obj)).set_uint32)(obj, key, value) }
    }

    unsafe fn set_guid(obj: *mut c_void, key: &Guid, value: &Guid) -> Hr {
        unsafe { ((*attrs_vtbl(obj)).set_guid)(obj, key, value) }
    }

    unsafe fn get_uint32(obj: *mut c_void, key: &Guid) -> Option<u32> {
        let mut value = 0u32;
        let hr = unsafe { ((*attrs_vtbl(obj)).get_uint32)(obj, key, &mut value) };
        (hr >= 0).then_some(value)
    }

    unsafe fn get_uint64(obj: *mut c_void, key: &Guid) -> Option<u64> {
        let mut value = 0u64;
        let hr = unsafe { ((*attrs_vtbl(obj)).get_uint64)(obj, key, &mut value) };
        (hr >= 0).then_some(value)
    }

    unsafe fn reader_vtbl(obj: *mut c_void) -> *const SourceReaderVtbl {
        unsafe { *(obj as *mut *const SourceReaderVtbl) }
    }

    /// Open the file and stream frames. Stops at once when `stop` is set.
    pub fn run(
        path: &str,
        full: bool,
        stop: &AtomicBool,
        pause: &AtomicBool,
        tx: &SyncSender<ColorImage>,
    ) {
        let com_ok = unsafe { CoInitializeEx(null_mut(), 0) >= 0 };
        unsafe {
            if MFStartup(MF_VERSION, MFSTARTUP_LITE) >= 0 {
                stream(path, full, stop, pause, tx);
                MFShutdown();
            }
        }
        if com_ok {
            unsafe { CoUninitialize() };
        }
    }

    unsafe fn stream(
        path: &str,
        full: bool,
        stop: &AtomicBool,
        pause: &AtomicBool,
        tx: &SyncSender<ColorImage>,
    ) {
        unsafe {
            let mut raw_attrs = null_mut();
            if MFCreateAttributes(&mut raw_attrs, 1) < 0 || raw_attrs.is_null() {
                return;
            }
            let attrs = Com(raw_attrs);
            if set_uint32(attrs.0, &READER_ENABLE_VIDEO_PROCESSING, 1) < 0 {
                return;
            }
            let url: Vec<u16> = path
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut raw_reader = null_mut();
            if MFCreateSourceReaderFromURL(url.as_ptr(), attrs.0, &mut raw_reader) < 0
                || raw_reader.is_null()
            {
                return;
            }
            let reader = Com(raw_reader);
            let reader_v = reader_vtbl(reader.0);
            ((*reader_v).set_stream_selection)(reader.0, ALL_STREAMS, 0);
            ((*reader_v).set_stream_selection)(reader.0, FIRST_VIDEO_STREAM, 1);

            let mut raw_type = null_mut();
            if MFCreateMediaType(&mut raw_type) < 0 || raw_type.is_null() {
                return;
            }
            let media_type = Com(raw_type);
            if set_guid(media_type.0, &MT_MAJOR_TYPE, &MEDIA_TYPE_VIDEO) < 0
                || set_guid(media_type.0, &MT_SUBTYPE, &VIDEO_FORMAT_RGB32) < 0
            {
                return;
            }
            if ((*reader_v).set_current_media_type)(
                reader.0,
                FIRST_VIDEO_STREAM,
                std::ptr::null(),
                media_type.0,
            ) < 0
            {
                return;
            }

            let mut raw_out = null_mut();
            if ((*reader_v).get_current_media_type)(reader.0, FIRST_VIDEO_STREAM, &mut raw_out) < 0
                || raw_out.is_null()
            {
                return;
            }
            let out_type = Com(raw_out);
            let frame_size = get_uint64(out_type.0, &MT_FRAME_SIZE).unwrap_or(0);
            let src_w = (frame_size >> 32) as u32;
            let src_h = (frame_size & 0xFFFF_FFFF) as u32;
            if src_w == 0 || src_h == 0 || src_w > 12000 || src_h > 12000 {
                return;
            }
            let stride_raw = get_uint32(out_type.0, &MT_DEFAULT_STRIDE).unwrap_or(src_w * 4);
            let stride = stride_raw as i32;
            let top_down = stride >= 0;
            let row = stride.unsigned_abs() as usize;
            let row_min = src_w as usize * 4;
            if row < row_min {
                return;
            }
            let longest = src_w.max(src_h);
            let scale = (MAX_SIDE as f32 / longest as f32).min(1.0);
            let dst_w = ((src_w as f32 * scale).round() as u32).max(1);
            let dst_h = ((src_h as f32 * scale).round() as u32).max(1);

            let mut previous_ts: Option<i64> = None;
            let mut loop_start_ts: Option<i64> = None;
            let mut empty_reads = 0u32;
            while !stop.load(Ordering::Relaxed) {
                if pause.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                }
                let mut actual_stream = 0u32;
                let mut flags = 0u32;
                let mut timestamp = 0i64;
                let mut raw_sample = null_mut();
                let hr = ((*reader_v).read_sample)(
                    reader.0,
                    FIRST_VIDEO_STREAM,
                    0,
                    &mut actual_stream,
                    &mut flags,
                    &mut timestamp,
                    &mut raw_sample,
                );
                if hr < 0 {
                    break;
                }
                let end_of_stream = flags & STREAM_ENDOFSTREAM != 0;
                let loop_cut = loop_start_ts
                    .is_some_and(|start| timestamp - start > MAX_LOOP_SECS * 10_000_000);
                if end_of_stream || loop_cut {
                    if !raw_sample.is_null() {
                        drop(Com(raw_sample));
                    }
                    if !full {
                        break;
                    }
                    let position = PropVariant {
                        vt: VT_I8,
                        r1: 0,
                        r2: 0,
                        r3: 0,
                        value: 0,
                        pad: 0,
                    };
                    if ((*reader_v).set_current_position)(reader.0, &GUID_NULL, &position) < 0 {
                        break;
                    }
                    previous_ts = None;
                    loop_start_ts = None;
                    continue;
                }
                if raw_sample.is_null() {
                    empty_reads += 1;
                    if empty_reads > 200 {
                        break;
                    }
                    thread::sleep(Duration::from_millis(2));
                    continue;
                }
                empty_reads = 0;
                if loop_start_ts.is_none() {
                    loop_start_ts = Some(timestamp);
                }
                let sample = Com(raw_sample);
                let sample_vtbl = *(sample.0 as *mut *const SampleVtbl);
                let mut raw_buffer = null_mut();
                if ((*sample_vtbl).convert_to_contiguous_buffer)(sample.0, &mut raw_buffer) < 0
                    || raw_buffer.is_null()
                {
                    continue;
                }
                let buffer = Com(raw_buffer);
                let buffer_vtbl = *(buffer.0 as *mut *const MediaBufferVtbl);
                let mut data_ptr: *mut u8 = null_mut();
                let mut max_len = 0u32;
                let mut cur_len = 0u32;
                if ((*buffer_vtbl).lock)(buffer.0, &mut data_ptr, &mut max_len, &mut cur_len) < 0
                    || data_ptr.is_null()
                {
                    continue;
                }
                let len = cur_len.min(max_len) as usize;
                let mut image: Option<ColorImage> = None;
                if len >= row.saturating_mul(src_h as usize) {
                    let data = std::slice::from_raw_parts(data_ptr, len);
                    image = Some(convert_rgb32(
                        data, src_w, src_h, row, top_down, dst_w, dst_h,
                    ));
                }
                ((*buffer_vtbl).unlock)(buffer.0);
                let Some(image) = image else { continue };

                if full {
                    match tx.try_send(image) {
                        Ok(()) => {}
                        // UI is behind: drop this frame instead of queueing.
                        Err(TrySendError::Full(_)) => {}
                        Err(TrySendError::Disconnected(_)) => break,
                    }
                } else {
                    let _ = tx.send(image);
                    break;
                }
                let interval_ms = match previous_ts {
                    Some(prev) => ((timestamp - prev) / 10_000)
                        .clamp(MIN_FRAME_MS as i64, 200) as u64,
                    None => MIN_FRAME_MS,
                };
                previous_ts = Some(timestamp);
                sleep_while_paused(stop, pause, interval_ms);
            }
        }
    }

    fn sleep_while_paused(stop: &AtomicBool, pause: &AtomicBool, ms: u64) {
        let mut left = ms;
        while left > 0 && !stop.load(Ordering::Relaxed) {
            if pause.load(Ordering::Relaxed) {
                // Paused: wait without spending the frame interval.
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            let step = left.min(10);
            thread::sleep(Duration::from_millis(step));
            left -= step;
        }
    }

    #[cfg(test)]
    pub fn decode_first_frame_for_test(path: &str) -> Option<ColorImage> {
        use std::sync::mpsc::RecvTimeoutError;
        let stop = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        let rx = spawn(path.to_string(), false, stop, pause);
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(image) => Some(image),
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => None,
        }
    }

    /// Convert an RGB32 (BGRX) frame to a scaled RGBA image.
    fn convert_rgb32(
        data: &[u8],
        src_w: u32,
        src_h: u32,
        row: usize,
        top_down: bool,
        dst_w: u32,
        dst_h: u32,
    ) -> ColorImage {
        let mut out = vec![0u8; (dst_w * dst_h * 4) as usize];
        let sw = src_w as usize;
        let sh = src_h as usize;
        for y in 0..dst_h as usize {
            let sy = (y * sh) / dst_h as usize;
            let src_row = if top_down { sy } else { sh - 1 - sy };
            let base = src_row * row;
            for x in 0..dst_w as usize {
                let sx = (x * sw) / dst_w as usize;
                let p = base + sx * 4;
                let d = (y * dst_w as usize + x) * 4;
                out[d] = data[p + 2];
                out[d + 1] = data[p + 1];
                out[d + 2] = data[p];
                out[d + 3] = 255;
            }
        }
        ColorImage::from_rgba_unmultiplied([dst_w as usize, dst_h as usize], &out)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/media/loop.mp4");

    #[test]
    fn decodes_checked_in_mp4_fixture() {
        let image = impl_win::decode_first_frame_for_test(FIXTURE).expect("first frame");
        let [width, height] = image.resolution();
        assert_eq!((width, height), (160, 90));
        // The test pattern is not a blank image: it has bright and dark areas.
        let pixels = image.as_raw();
        assert!(pixels.chunks_exact(4).any(|p| p[0] > 200 && p[1] > 200 && p[2] > 200));
    }

    #[test]
    fn full_mp4_loop_sends_more_than_one_frame() {
        let stop = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        let rx = spawn(FIXTURE.to_string(), true, stop.clone(), pause);
        let first = rx.recv_timeout(Duration::from_secs(10));
        assert!(first.is_ok(), "first frame arrives");
        let second = rx.recv_timeout(Duration::from_secs(10));
        assert!(second.is_ok(), "second frame arrives");
        stop.store(true, Ordering::Relaxed);
    }

    #[test]
    fn bad_mp4_returns_no_frame() {
        let stop = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        let rx = spawn("Z:/no/such/clip.mp4".into(), false, stop, pause);
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_err());
    }
}
