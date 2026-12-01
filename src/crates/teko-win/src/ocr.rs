//! Local text recognition with Windows.Media.Ocr. Nothing leaves the PC.
use crate::screen::{Bgra, Rect};
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OcrText {
    /// All lines joined with '\n'.
    pub text: String,
    /// Each line with its bounds in image pixels.
    pub lines: Vec<(String, Rect)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OcrError {
    /// The asked language (or, with None, every profile language) has no OCR pack installed.
    NoLanguage,
    /// Wider or taller than OcrEngine::MaxImageDimension.
    TooLarge,
    Os(windows::core::Error),
}

impl From<windows::core::Error> for OcrError {
    fn from(e: windows::core::Error) -> Self {
        OcrError::Os(e)
    }
}

fn with_com<T>(f: impl FnOnce() -> T) -> T {
    let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let out = f();
    if inited {
        unsafe { CoUninitialize() };
    }
    out
}

/// BCP-47 tags of the installed OCR languages, e.g. ["en-US", "fr-FR"].
pub fn languages() -> Result<Vec<String>, OcrError> {
    with_com(|| {
        let list = OcrEngine::AvailableRecognizerLanguages()?;
        Ok(list
            .into_iter()
            .filter_map(|l| l.LanguageTag().ok())
            .map(|t| t.to_string())
            .collect())
    })
}

/// Recognises the text in `img`. `lang` is a BCP-47 tag; None uses the user's profile languages.
/// Blocks until the engine answers. shortcut: images over MaxImageDimension are refused, not
/// downscaled; tile or scale if full multi-monitor OCR is ever needed.
pub fn recognize(img: &Bgra, lang: Option<&str>) -> Result<OcrText, OcrError> {
    with_com(|| {
        let max = OcrEngine::MaxImageDimension()?;
        if img.width > max || img.height > max {
            return Err(OcrError::TooLarge);
        }
        let writer = DataWriter::new()?;
        writer.WriteBytes(&img.data)?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            img.width as i32,
            img.height as i32,
            BitmapAlphaMode::Ignore,
        )?;
        read(&bitmap, lang)
    })
}

/// Text in an image file (PNG, JPEG, BMP, GIF, TIFF...), read on this PC. A picture larger than
/// the engine takes is scaled down to fit first.
pub fn recognize_file(path: &std::path::Path, lang: Option<&str>) -> Result<OcrText, OcrError> {
    use windows::Graphics::Imaging::{
        BitmapDecoder, BitmapTransform, ColorManagementMode, ExifOrientationMode,
    };
    use windows::Storage::{FileAccessMode, StorageFile};
    with_com(|| {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
        let stream = file.OpenAsync(FileAccessMode::Read)?.get()?;
        let dec = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let (w, h) = (dec.OrientedPixelWidth()?, dec.OrientedPixelHeight()?);
        let max = OcrEngine::MaxImageDimension()?;
        let k = (max as f64 / w.max(h).max(1) as f64).min(1.0);
        let t = BitmapTransform::new()?;
        t.SetScaledWidth(((w as f64 * k) as u32).max(1))?;
        t.SetScaledHeight(((h as f64 * k) as u32).max(1))?;
        let bitmap = dec
            .GetSoftwareBitmapTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                &t,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .get()?;
        read(&bitmap, lang)
    })
}

fn read(bitmap: &SoftwareBitmap, lang: Option<&str>) -> Result<OcrText, OcrError> {
    let engine = match lang {
        Some(tag) => {
            let l = Language::CreateLanguage(&HSTRING::from(tag))?;
            if !OcrEngine::IsLanguageSupported(&l)? {
                return Err(OcrError::NoLanguage);
            }
            OcrEngine::TryCreateFromLanguage(&l)
        }
        None => OcrEngine::TryCreateFromUserProfileLanguages(),
    }
    .map_err(|_| OcrError::NoLanguage)?; // a null engine surfaces as an error here

    let result = engine.RecognizeAsync(bitmap)?.get()?;

    let mut lines = Vec::new();
    for line in result.Lines()? {
        let text = line.Text()?.to_string();
        let mut b: Option<(f32, f32, f32, f32)> = None;
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            let (l, t, rr, bb) = (r.X, r.Y, r.X + r.Width, r.Y + r.Height);
            b = Some(match b {
                None => (l, t, rr, bb),
                Some((a, c, d, e)) => (a.min(l), c.min(t), d.max(rr), e.max(bb)),
            });
        }
        let (l, t, r, bt) = b.unwrap_or_default();
        lines.push((
            text,
            Rect {
                x: l.floor() as i32,
                y: t.floor() as i32,
                w: (r - l).ceil() as i32,
                h: (bt - t).ceil() as i32,
            },
        ));
    }
    Ok(OcrText {
        text: lines
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        lines,
    })
}
