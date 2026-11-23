//! SVG to premultiplied BGRA, the pixel format UpdateLayeredWindow needs.

use resvg::{tiny_skia, usvg};

/// Renders `svg` scaled to a `size`x`size` square. Returns premultiplied BGRA, row-major, top-down.
pub fn render_bgra(svg: &[u8], size: u32) -> Result<Vec<u8>, String> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size).ok_or("size must be > 0")?;
    let s = tree.size();
    let scale = size as f32 / s.width().max(s.height());
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut buf = pixmap.take(); // premultiplied RGBA
    for p in buf.as_chunks_mut::<4>().0 {
        p.swap(0, 2); // RGBA -> BGRA
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PEBBLE_SVG;

    fn px(buf: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn output_is_size_squared_bgra() {
        let b = render_bgra(PEBBLE_SVG, 90).unwrap();
        assert_eq!(b.len(), 90 * 90 * 4);
    }
    #[test]
    fn corner_transparent_body_opaque() {
        let b = render_bgra(PEBBLE_SVG, 100).unwrap();
        assert_eq!(
            px(&b, 100, 1, 1)[3],
            0,
            "top-left corner is outside the stone"
        );
        assert_eq!(px(&b, 100, 40, 70)[3], 255, "lower body is solid");
    }
    #[test]
    fn premultiplied_channels_never_exceed_alpha() {
        let b = render_bgra(PEBBLE_SVG, 64).unwrap();
        for p in b.as_chunks::<4>().0 {
            assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
        }
    }
    #[test]
    fn bad_svg_is_an_error_not_a_panic() {
        assert!(render_bgra(b"<svg", 32).is_err());
    }
    #[test]
    fn zero_size_is_an_error() {
        assert!(render_bgra(PEBBLE_SVG, 0).is_err());
    }
}
