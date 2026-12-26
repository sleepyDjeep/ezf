//! Tiny GIF decoder for looping backgrounds, art and previews.
//!
//! Decodes GIF87a / GIF89a into RGBA frames with delays. Frames are composited
//! with the GIF disposal rules, so transparent and partial-frame animations
//! look right. Decoding runs off the UI thread. A first-frame decode is cheap;
//! a full decode picks a smaller size when a loop has many frames so memory
//! stays small.

use image::imageops::FilterType;
use image::RgbaImage;

/// Largest side kept for a full GIF loop.
pub const MAX_SIDE: u32 = 960;
/// Largest side kept for a first-frame decode.
const FIRST_SIDE: u32 = 480;
/// Most frames kept in one loop.
pub const MAX_FRAMES: usize = 600;
/// Most memory kept for one decoded loop (64 MB).
pub const MAX_CLIP_BYTES: usize = 64 * 1024 * 1024;
/// Largest GIF canvas side accepted.
const MAX_CANVAS: u32 = 12000;

/// Decoded GIF loop: RGBA frames (tightly packed, `width * height * 4` bytes).
pub struct GifClip {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<Vec<u8>>,
    pub delays_ms: Vec<u32>,
}

/// Decode GIF bytes. With `full` false only the first frame is decoded.
pub fn decode(bytes: &[u8], full: bool) -> Result<GifClip, String> {
    let mut p = Parser { data: bytes, pos: 0 };
    let header = p.read(6)?;
    if header != b"GIF87a" && header != b"GIF89a" {
        return Err("not a GIF file".into());
    }
    let width = p.u16le()? as u32;
    let height = p.u16le()? as u32;
    if width == 0 || height == 0 || width > MAX_CANVAS || height > MAX_CANVAS {
        return Err(format!("GIF size {width}x{height} is not supported"));
    }
    let packed = p.byte()?;
    let _bg = p.byte()?;
    let _aspect = p.byte()?;
    let global_table = if packed & 0x80 != 0 {
        Some(read_table(&mut p, packed & 0x07)?)
    } else {
        None
    };

    // Full loops pick the largest size where every frame fits. Long or
    // heavy GIFs shrink further and, as a last resort, keep the first frames
    // that fit instead of failing to load.
    let mut frame_total = 1usize;
    let target = if full {
        let scanned = count_frames(bytes).max(1);
        let wanted = scanned.min(MAX_FRAMES);
        let mut chosen = None;
        for side in [MAX_SIDE, 720, 540, 480, 360, 240, 160] {
            let (tw, th) = scaled_size(width, height, side);
            let per = u64::from(tw) * u64::from(th) * 4;
            let fits = (MAX_CLIP_BYTES as u64 / per.max(1)) as usize;
            if fits >= wanted {
                chosen = Some((side, wanted));
                break;
            }
        }
        match chosen {
            Some((side, frames)) => {
                frame_total = frames.max(1);
                side
            }
            None => {
                let (tw, th) = scaled_size(width, height, 160);
                let per = u64::from(tw) * u64::from(th) * 4;
                let fits = (MAX_CLIP_BYTES as u64 / per.max(1)) as usize;
                frame_total = fits.clamp(1, wanted.max(1));
                160
            }
        }
    } else {
        FIRST_SIDE
    };

    let mut canvas = vec![0u8; (width * height * 4) as usize];
    let mut frames: Vec<Vec<u8>> = Vec::new();
    let mut delays: Vec<u32> = Vec::new();
    let mut gce = Gce::default();

    loop {
        let block = match p.byte() {
            Ok(b) => b,
            Err(_) => break,
        };
        match block {
            0x21 => {
                let label = p.byte()?;
                if label == 0xF9 {
                    let size = p.byte()?;
                    let data = p.read(size as usize)?;
                    if data.len() >= 4 {
                        let flags = data[0];
                        let delay = u16::from_le_bytes([data[1], data[2]]);
                        gce.delay_ms = if delay <= 1 { 100 } else { u32::from(delay) * 10 };
                        gce.disposal = (flags >> 2) & 0x07;
                        gce.transparent = if flags & 0x01 != 0 {
                            Some(data[3])
                        } else {
                            None
                        };
                    }
                    let _ = p.sub_blocks()?;
                } else {
                    let _ = p.sub_blocks()?;
                }
            }
            0x2C => {
                let left = p.u16le()? as u32;
                let top = p.u16le()? as u32;
                let fw = p.u16le()? as u32;
                let fh = p.u16le()? as u32;
                let image_packed = p.byte()?;
                let local_table = if image_packed & 0x80 != 0 {
                    Some(read_table(&mut p, image_packed & 0x07)?)
                } else {
                    None
                };
                let table = local_table
                    .as_ref()
                    .or(global_table.as_ref())
                    .ok_or("GIF has no color table")?;
                let min_code = p.byte()?;
                let data = p.sub_blocks()?;
                if fw == 0 || fh == 0 || fw > MAX_CANVAS || fh > MAX_CANVAS {
                    return Err("bad GIF frame size".into());
                }
                let indices = lzw_decode(min_code, &data, (fw * fh) as usize)?;
                let saved = if gce.disposal == 3 {
                    Some(canvas.clone())
                } else {
                    None
                };
                let interlace = image_packed & 0x40 != 0;
                let rows = row_order(fh, interlace);
                for (row_index, &row) in rows.iter().enumerate() {
                    let y = top + row;
                    if y >= height {
                        continue;
                    }
                    for x in 0..fw {
                        let color_index = indices
                            .get(row_index * fw as usize + x as usize)
                            .copied()
                            .unwrap_or(0);
                        if gce.transparent == Some(color_index) {
                            continue;
                        }
                        let tx = left + x;
                        if tx >= width {
                            continue;
                        }
                        let c = table.get(color_index as usize).copied().unwrap_or([0, 0, 0]);
                        let at = ((y * width + tx) * 4) as usize;
                        canvas[at] = c[0];
                        canvas[at + 1] = c[1];
                        canvas[at + 2] = c[2];
                        canvas[at + 3] = 255;
                    }
                }
                frames.push(scale_frame(&canvas, width, height, target));
                delays.push(gce.delay_ms);
                match gce.disposal {
                    2 => {
                        for y in top..(top + fh).min(height) {
                            for x in left..(left + fw).min(width) {
                                let at = ((y * width + x) * 4) as usize;
                                canvas[at..at + 4].copy_from_slice(&[0, 0, 0, 0]);
                            }
                        }
                    }
                    3 => {
                        if let Some(previous) = saved {
                            canvas = previous;
                        }
                    }
                    _ => {}
                }
                gce = Gce::default();
                if !full || frames.len() >= frame_total {
                    break;
                }
            }
            0x3B => break,
            _ => return Err("bad GIF block".into()),
        }
    }
    if frames.is_empty() {
        return Err("GIF has no frames".into());
    }
    let (tw, th) = scaled_size(width, height, target);
    Ok(GifClip {
        width: tw,
        height: th,
        frames,
        delays_ms: delays,
    })
}

#[derive(Default)]
struct Gce {
    delay_ms: u32,
    disposal: u8,
    transparent: Option<u8>,
}

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn byte(&mut self) -> Result<u8, String> {
        let value = self
            .data
            .get(self.pos)
            .copied()
            .ok_or("unexpected end of GIF")?;
        self.pos += 1;
        Ok(value)
    }

    fn u16le(&mut self) -> Result<u16, String> {
        let lo = self.byte()?;
        let hi = self.byte()?;
        Ok(u16::from_le_bytes([lo, hi]))
    }

    fn read(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(count)
            .filter(|&end| end <= self.data.len())
            .ok_or("unexpected end of GIF")?;
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    /// Skip a block: length byte followed by data, ending with a zero byte.
    fn skip_sub_blocks(&mut self) -> Result<(), String> {
        loop {
            let len = self.byte()?;
            if len == 0 {
                return Ok(());
            }
            self.read(len as usize)?;
        }
    }

    /// Read and join a block's sub-blocks.
    fn sub_blocks(&mut self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        loop {
            let len = self.byte()?;
            if len == 0 {
                return Ok(out);
            }
            out.extend_from_slice(self.read(len as usize)?);
        }
    }
}

fn read_table(p: &mut Parser, bits: u8) -> Result<Vec<[u8; 3]>, String> {
    let count = 2usize << bits;
    let data = p.read(count * 3)?;
    let mut out = Vec::with_capacity(count);
    for chunk in data.chunks_exact(3) {
        out.push([chunk[0], chunk[1], chunk[2]]);
    }
    Ok(out)
}

/// Count image blocks without decoding pixels.
fn count_frames(data: &[u8]) -> usize {
    let mut p = Parser { data, pos: 0 };
    let mut count = 0;
    let Ok(header) = p.read(6) else { return 0 };
    if header != b"GIF87a" && header != b"GIF89a" {
        return 0;
    }
    // Header (6) plus logical screen descriptor width, height, packed, bg, aspect (7).
    if p.read(7).is_err() {
        return 0;
    }
    let packed = data[10];
    if packed & 0x80 != 0 {
        if p.read((2usize << (packed & 0x07)) * 3).is_err() {
            return 0;
        }
    }
    loop {
        let Ok(block) = p.byte() else { break };
        match block {
            0x21 => {
                if p.byte().is_err() || p.skip_sub_blocks().is_err() {
                    break;
                }
            }
            0x2C => {
                let mut desc = [0u8; 9];
                for b in &mut desc {
                    let Ok(v) = p.byte() else { return count };
                    *b = v;
                }
                if desc[8] & 0x80 != 0 {
                    if p.read((2usize << (desc[8] & 0x07)) * 3).is_err() {
                        return count;
                    }
                }
                if p.byte().is_err() || p.skip_sub_blocks().is_err() {
                    return count;
                }
                count += 1;
            }
            0x3B => break,
            _ => break,
        }
    }
    count
}

fn row_order(height: u32, interlace: bool) -> Vec<u32> {
    if !interlace {
        return (0..height).collect();
    }
    let mut rows = Vec::with_capacity(height as usize);
    for &(start, step) in &[(0u32, 8u32), (4, 8), (2, 4), (1, 2)] {
        let mut y = start;
        while y < height {
            rows.push(y);
            y += step;
        }
    }
    rows
}

fn scaled_size(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_side {
        return (width, height);
    }
    let scale = f64::from(max_side) / f64::from(longest);
    (
        ((f64::from(width) * scale).round() as u32).max(1),
        ((f64::from(height) * scale).round() as u32).max(1),
    )
}

fn scale_frame(canvas: &[u8], width: u32, height: u32, max_side: u32) -> Vec<u8> {
    let (tw, th) = scaled_size(width, height, max_side);
    if tw == width && th == height {
        return canvas.to_vec();
    }
    let img = RgbaImage::from_raw(width, height, canvas.to_vec()).expect("canvas size is right");
    let resized = image::imageops::resize(&img, tw, th, FilterType::Triangle);
    resized.into_raw()
}

/// Decode GIF LZW data into color indices. Stops after `pixel_count`.
fn lzw_decode(min_code_size: u8, data: &[u8], pixel_count: usize) -> Result<Vec<u8>, String> {
    if !(2..=8).contains(&min_code_size) {
        return Err("bad GIF LZW code size".into());
    }
    let clear = 1u16 << min_code_size;
    let end = clear + 1;
    let mut code_size = min_code_size + 1;
    let mut next_code = end + 1;
    let mut prefix = vec![0u16; 4096];
    let mut suffix = vec![0u8; 4096];
    let mut out: Vec<u8> = Vec::with_capacity(pixel_count.min(1 << 20));
    let mut bit_pos: usize = 0;
    let total_bits = data.len() * 8;
    let mut prev: Option<u16> = None;
    let mut prev_first: u8 = 0;

    let read_code = |bit_pos: &mut usize, size: u8| -> Option<u16> {
        if *bit_pos + size as usize > total_bits {
            return None;
        }
        let mut value = 0u16;
        for i in 0..size as usize {
            let at = *bit_pos + i;
            let bit = (data[at / 8] >> (at % 8)) & 1;
            value |= u16::from(bit) << i;
        }
        *bit_pos += size as usize;
        Some(value)
    };

    loop {
        let Some(code) = read_code(&mut bit_pos, code_size) else { break };
        if code == clear {
            code_size = min_code_size + 1;
            next_code = end + 1;
            prev = None;
            continue;
        }
        if code == end {
            break;
        }
        let mut cur: Vec<u8> = Vec::new();
        match prev {
            None => {
                if code >= clear {
                    return Err("bad first GIF code".into());
                }
                cur.push(code as u8);
            }
            Some(previous) => {
                if code < next_code {
                    expand_code(code, clear, &prefix, &suffix, &mut cur)?;
                } else if code == next_code {
                    expand_code(previous, clear, &prefix, &suffix, &mut cur)?;
                    cur.push(prev_first);
                } else {
                    return Err("bad GIF code".into());
                }
                if next_code < 4096 {
                    prefix[next_code as usize] = previous;
                    suffix[next_code as usize] = cur[0];
                    next_code += 1;
                    if next_code == (1 << code_size) && code_size < 12 {
                        code_size += 1;
                    }
                }
            }
        }
        prev_first = cur[0];
        out.extend_from_slice(&cur);
        prev = Some(code);
        if out.len() >= pixel_count {
            break;
        }
    }
    out.truncate(pixel_count);
    if out.len() < pixel_count {
        out.resize(pixel_count, 0);
    }
    Ok(out)
}

fn expand_code(
    mut code: u16,
    clear: u16,
    prefix: &[u16],
    suffix: &[u8],
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let start = out.len();
    let mut guard = 0;
    while code >= clear {
        if code as usize >= prefix.len() || guard > 4200 {
            return Err("bad GIF dictionary code".into());
        }
        out.push(suffix[code as usize]);
        code = prefix[code as usize];
        guard += 1;
    }
    out.push(code as u8);
    out[start..].reverse();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a small GIF with `pixels` per frame. Each frame is encoded with a
    /// clear code before every pixel, which is valid LZW and keeps the test
    /// encoder tiny. The color table has 4 colors: red, green, blue, white.
    fn test_gif(frames: &[&[u8]], width: u16, height: u16, delays: &[u16]) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(b"GIF89a");
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.push(0x80 | 0x01); // global table, 4 colors
        out.push(0);
        out.push(0);
        out.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
        for (frame_index, pixels) in frames.iter().enumerate() {
            out.extend_from_slice(&[0x21, 0xF9, 4]);
            out.push(0x04); // disposal: do not dispose
            let delay = delays.get(frame_index).copied().unwrap_or(10);
            out.extend_from_slice(&delay.to_le_bytes());
            out.push(0); // no transparent index
            out.push(0); // block terminator
            out.push(0x2C);
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&width.to_le_bytes());
            out.extend_from_slice(&height.to_le_bytes());
            out.push(0); // no local table, not interlaced
            out.push(2); // min code size: 4 colors
            // Codes: clear(4), pixel, clear(4), pixel, ..., end(5), 3 bits each.
            let mut bits: Vec<u8> = Vec::new();
            let mut push_code = |code: u16| {
                for bit in 0..3 {
                    bits.push(((code >> bit) & 1) as u8);
                }
            };
            for &pixel in *pixels {
                push_code(4);
                push_code(u16::from(pixel));
            }
            push_code(5);
            let mut compressed = Vec::new();
            for chunk in bits.chunks(8) {
                let mut byte = 0u8;
                for (i, bit) in chunk.iter().enumerate() {
                    byte |= bit << i;
                }
                compressed.push(byte);
            }
            out.push(compressed.len() as u8);
            out.extend_from_slice(&compressed);
            out.push(0); // block terminator
        }
        out.push(0x3B);
        out
    }

    #[test]
    fn decodes_frames_pixels_and_delays() {
        let bytes = test_gif(&[&[0, 1, 2, 3], &[2, 2, 2, 2]], 2, 2, &[10, 20]);
        let clip = decode(&bytes, true).unwrap();
        assert_eq!((clip.width, clip.height), (2, 2));
        assert_eq!(clip.frames.len(), 2);
        assert_eq!(clip.delays_ms, vec![100, 200]);
        assert_eq!(&clip.frames[0][0..4], &[255, 0, 0, 255]);
        assert_eq!(&clip.frames[0][4..8], &[0, 255, 0, 255]);
        assert_eq!(&clip.frames[0][8..12], &[0, 0, 255, 255]);
        assert_eq!(&clip.frames[0][12..16], &[255, 255, 255, 255]);
        assert_eq!(&clip.frames[1][0..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn first_frame_only_decode_is_truncated() {
        let bytes = test_gif(&[&[0, 1, 2, 3], &[2, 2, 2, 2]], 2, 2, &[10, 20]);
        let clip = decode(&bytes, false).unwrap();
        assert_eq!(clip.frames.len(), 1);
        assert_eq!(clip.delays_ms.len(), 1);
    }

    #[test]
    fn decodes_checked_in_gif_fixture() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/media/loop.gif");
        let bytes = std::fs::read(path).unwrap();
        let clip = decode(&bytes, true).unwrap();
        assert_eq!(clip.frames.len(), 8);
        assert_eq!((clip.width, clip.height), (160, 90));
        assert_eq!(clip.delays_ms[0], 70);
        assert_eq!(clip.frames[0].len(), 160 * 90 * 4);
        let first = decode(&bytes, false).unwrap();
        assert_eq!(first.frames.len(), 1);
    }

    #[test]
    fn bad_data_is_rejected() {
        assert!(decode(b"not a gif", true).is_err());
        assert!(decode(b"GIF89a", true).is_err());
        let mut bytes = test_gif(&[&[0, 1, 2, 3]], 2, 2, &[10]);
        bytes.truncate(30);
        assert!(decode(&bytes, true).is_err());
    }
}
