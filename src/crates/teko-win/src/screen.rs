//! Screenshots with GDI BitBlt from the screen DC, and PNG encoding for "ask about region".
use std::mem::size_of;
use windows::core::{Error, Result};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
    SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// A screen rectangle in pixels (virtual-screen coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Top-down 32-bit pixels, 4 bytes each in B, G, R, A order. Alpha is always 255.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bgra {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Bgra {
    /// The [b, g, r, a] of the pixel at (x, y).
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]
    }
}

/// Copies the pixels of a screen rectangle. Areas outside every monitor come back black.
pub fn capture_rect(x: i32, y: i32, w: i32, h: i32) -> Result<Bgra> {
    if w <= 0 || h <= 0 {
        return Err(Error::from(E_INVALIDARG));
    }
    let mut data = vec![0u8; w as usize * h as usize * 4];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // negative: top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let lines = unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err(Error::from_win32());
        }
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        // CAPTUREBLT includes layered windows (popups, tooltips) in the copy.
        let blit = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
        SelectObject(mem, old);
        let lines = match blit {
            Ok(()) => GetDIBits(
                mem,
                bmp,
                0,
                h as u32,
                Some(data.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            ),
            Err(_) => 0,
        };
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        lines
    };
    if lines != h {
        return Err(Error::from_win32());
    }
    // GDI leaves alpha at 0; make the image opaque for PNG and OCR.
    data.as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|p| p[3] = 255);
    Ok(Bgra {
        width: w as u32,
        height: h as u32,
        data,
    })
}

/// The bounds of all monitors together.
pub fn virtual_screen() -> Rect {
    unsafe {
        Rect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

/// Copies every monitor at once (the region picker's backdrop).
pub fn capture_virtual_screen() -> Result<Bgra> {
    let r = virtual_screen();
    capture_rect(r.x, r.y, r.w, r.h)
}

/// Shrinks `img` by area averaging so its longest edge is at most `max_edge`; a smaller image
/// comes back unchanged.
pub fn downscale(img: &Bgra, max_edge: u32) -> Bgra {
    let long = img.width.max(img.height);
    if long <= max_edge || max_edge == 0 || img.width == 0 || img.height == 0 {
        return img.clone();
    }
    let w = (img.width as u64 * max_edge as u64 / long as u64).max(1) as u32;
    let h = (img.height as u64 * max_edge as u64 / long as u64).max(1) as u32;
    let mut data = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        let y0 = (y as u64 * img.height as u64 / h as u64) as u32;
        let y1 = (((y as u64 + 1) * img.height as u64 / h as u64) as u32).max(y0 + 1);
        for x in 0..w {
            let x0 = (x as u64 * img.width as u64 / w as u64) as u32;
            let x1 = (((x as u64 + 1) * img.width as u64 / w as u64) as u32).max(x0 + 1);
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let p = img.pixel(sx, sy);
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += v as u32;
                    }
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            data.extend(sum.iter().map(|s| (s / n) as u8));
        }
    }
    Bgra {
        width: w,
        height: h,
        data,
    }
}

/// Encodes the image as an RGBA PNG.
pub fn encode_png(img: &Bgra) -> std::result::Result<Vec<u8>, png::EncodingError> {
    let rgba: Vec<u8> = img
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(&rgba)?;
    writer.finish()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> Bgra {
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                data.extend([x as u8, y as u8, 7, 255]);
            }
        }
        Bgra {
            width: w,
            height: h,
            data,
        }
    }

    #[test]
    fn downscale_fits_the_longest_edge_and_keeps_the_aspect() {
        let small = downscale(&gradient(400, 200), 100);
        assert_eq!((small.width, small.height), (100, 50));
        assert_eq!(small.data.len(), 100 * 50 * 4);
        assert!(small.data.chunks(4).all(|p| p[3] == 255 && p[2] == 7));
        let same = gradient(30, 20);
        assert_eq!(downscale(&same, 100), same, "a small image is untouched");
        let thin = downscale(&gradient(1000, 3), 10);
        assert_eq!((thin.width, thin.height), (10, 1), "never zero rows");
    }

    #[test]
    fn downscale_averages_a_block() {
        let img = Bgra {
            width: 2,
            height: 2,
            data: vec![
                0, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255, 100, 100, 100, 255,
            ],
        };
        let one = downscale(&img, 1);
        assert_eq!(one.pixel(0, 0), [100, 100, 100, 255]);
    }

    #[test]
    fn png_round_trips_bgra_as_rgba() {
        let img = Bgra {
            width: 2,
            height: 1,
            data: vec![1, 2, 3, 255, 10, 20, 30, 128],
        };
        let bytes = encode_png(&img).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(&buf[..8], &[3, 2, 1, 255, 30, 20, 10, 128]);
    }

    #[test]
    fn empty_rect_is_rejected() {
        assert!(capture_rect(0, 0, 0, 5).is_err());
        assert!(capture_rect(0, 0, 5, -1).is_err());
    }
}
