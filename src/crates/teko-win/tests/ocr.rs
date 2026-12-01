//! OCR of text this test draws with GDI into its own memory bitmap (no screen involved).
#![cfg(windows)]

use std::mem::size_of;
use teko_win::ocr::{self, OcrError};
use teko_win::screen::Bgra;
use windows::core::w;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;

/// A white `w`x`h` bitmap with `text` in black 48 px Segoe UI at (20, 20).
fn render(text: &str, w: i32, h: i32) -> Bgra {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let old = SelectObject(dc, bmp.into());
        FillRect(
            dc,
            &RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            HBRUSH(GetStockObject(WHITE_BRUSH).0),
        );
        let font = CreateFontW(
            -48,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let _ = TextOutW(dc, 20, 20, &wide);
        let _ = GdiFlush();
        let data = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
        SelectObject(dc, old_font);
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        Bgra {
            width: w as u32,
            height: h as u32,
            data,
        }
    }
}

#[test]
fn reads_text_drawn_into_a_bitmap() {
    let img = render("Hello Teko pebble", 640, 100);
    let out = ocr::recognize(&img, None).unwrap();
    let low = out.text.to_lowercase();
    assert!(
        low.contains("hello") && low.contains("teko") && low.contains("pebble"),
        "got {:?}",
        out.text
    );
    let (_, r) = &out.lines[0];
    assert!(
        r.x >= 10 && r.y >= 10 && r.w > 200 && r.h > 20,
        "line rect {r:?}"
    );
}

#[test]
fn lists_languages_and_refuses_missing_ones() {
    let langs = ocr::languages().unwrap();
    assert!(!langs.is_empty(), "no OCR language installed");
    let img = render("x", 64, 64);
    assert_eq!(
        ocr::recognize(&img, Some("zu-ZA")).unwrap_err(),
        OcrError::NoLanguage,
        "installed: {langs:?}"
    );
    let first = langs[0].clone();
    assert!(ocr::recognize(&img, Some(&first)).is_ok());
}

#[test]
fn reads_text_from_an_image_file() {
    let img = render("Dropped on Kumo", 640, 100);
    let f = std::env::temp_dir().join(format!("teko-ocr-{}.png", std::process::id()));
    std::fs::write(&f, teko_win::screen::encode_png(&img).unwrap()).unwrap();
    let out = ocr::recognize_file(&f, None).unwrap();
    std::fs::remove_file(&f).unwrap();
    let low = out.text.to_lowercase();
    assert!(
        low.contains("dropped") && low.contains("kumo"),
        "got {:?}",
        out.text
    );
    assert!(ocr::recognize_file(std::path::Path::new(r"C:\no\such.png"), None).is_err());
}
