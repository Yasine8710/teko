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

/// Bilinear sample of premultiplied BGRA at (x, y) in pixels; outside the image is transparent.
fn sample(src: &[u8], size: u32, x: f32, y: f32) -> [f32; 4] {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |ix: i32, iy: i32| -> [f32; 4] {
        if ix < 0 || iy < 0 || ix >= size as i32 || iy >= size as i32 {
            return [0.0; 4];
        }
        let i = ((iy as u32 * size + ix as u32) * 4) as usize;
        [
            src[i] as f32,
            src[i + 1] as f32,
            src[i + 2] as f32,
            src[i + 3] as f32,
        ]
    };
    let (a, b, c, d) = (
        at(x0 as i32, y0 as i32),
        at(x0 as i32 + 1, y0 as i32),
        at(x0 as i32, y0 as i32 + 1),
        at(x0 as i32 + 1, y0 as i32 + 1),
    );
    let mut out = [0.0; 4];
    for k in 0..4 {
        out[k] =
            (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy;
    }
    out
}

/// Scales `src` by `sx` along the direction `angle` (radians) and by `sy` across it, about the
/// centre, keeping the size. This is how Pebble stretches along its flight and squashes on
/// arrival; the picture is resampled, not re-rendered, so a frame costs well under a millisecond.
pub fn deform(src: &[u8], size: u32, sx: f32, sy: f32, angle: f32) -> Vec<u8> {
    let n = size as usize;
    let mut out = vec![0u8; n * n * 4];
    let (sx, sy) = (sx.max(0.05), sy.max(0.05));
    let (c, s) = (angle.cos(), angle.sin());
    let mid = (size as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            // Destination to source: undo the rotation, the scale, then rotate back.
            let (dx, dy) = (x as f32 - mid, y as f32 - mid);
            let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
            let (u, v) = (u / sx, v / sy);
            let (px, py) = (u * c - v * s + mid, u * s + v * c + mid);
            let p = sample(src, size, px, py);
            let i = (y * n + x) * 4;
            for k in 0..4 {
                out[i + k] = p[k].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Rotates `src` by `rot` degrees and scales it by `sx`, `sy` about the centre, keeping the size:
/// the pose of Pebble's idle life. Resampled, not re-rendered. Walks the source along each row
/// with fixed steps and blends in integers, which is several times faster than `deform`.
pub fn transform(src: &[u8], size: u32, rot: f32, sx: f32, sy: f32) -> Vec<u8> {
    let n = size as usize;
    let mut out = vec![0u8; n * n * 4];
    let (sx, sy) = (sx.max(0.05), sy.max(0.05));
    let a = rot.to_radians();
    let (c, s) = (a.cos(), a.sin());
    let mid = (size as f32 - 1.0) / 2.0;
    // Destination (x, y) to source: u = (dx*c + dy*s)/sx + mid, v = (-dx*s + dy*c)/sy + mid.
    let (ux, uy, vx, vy) = (c / sx, s / sx, -s / sy, c / sy);
    let last = n as i32 - 1;
    for y in 0..n {
        let dy = y as f32 - mid;
        let mut u = (-mid) * ux + dy * uy + mid;
        let mut v = (-mid) * vx + dy * vy + mid;
        let row = y * n * 4;
        for x in 0..n {
            let (ix, iy) = (u.floor() as i32, v.floor() as i32);
            if ix >= -1 && iy >= -1 && ix <= last && iy <= last {
                let fx = ((u - ix as f32) * 256.0) as u32;
                let fy = ((v - iy as f32) * 256.0) as u32;
                let at = |px: i32, py: i32| -> [u32; 4] {
                    if px < 0 || py < 0 || px > last || py > last {
                        return [0; 4];
                    }
                    let i = (py as usize * n + px as usize) * 4;
                    [
                        u32::from(src[i]),
                        u32::from(src[i + 1]),
                        u32::from(src[i + 2]),
                        u32::from(src[i + 3]),
                    ]
                };
                let (p00, p10, p01, p11) = (
                    at(ix, iy),
                    at(ix + 1, iy),
                    at(ix, iy + 1),
                    at(ix + 1, iy + 1),
                );
                let o = row + x * 4;
                for k in 0..4 {
                    let top = p00[k] * (256 - fx) + p10[k] * fx;
                    let bottom = p01[k] * (256 - fx) + p11[k] * fx;
                    out[o + k] = ((top * (256 - fy) + bottom * fy + 32_768) >> 16) as u8;
                }
            }
            u += ux;
            v += vx;
        }
    }
    out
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
    fn alpha_sum(b: &[u8]) -> u64 {
        b.as_chunks::<4>().0.iter().map(|p| p[3] as u64).sum()
    }

    #[test]
    fn deform_by_one_is_the_same_picture() {
        let b = render_bgra(PEBBLE_SVG, 64).unwrap();
        let d = deform(&b, 64, 1.0, 1.0, 0.0);
        let worst = b
            .iter()
            .zip(&d)
            .map(|(a, c)| (*a as i32 - *c as i32).abs())
            .max()
            .unwrap();
        assert!(worst <= 2, "identity moved pixels by {worst}");
        let rot = deform(&b, 64, 1.0, 1.0, 1.3);
        assert!(
            b.iter()
                .zip(&rot)
                .map(|(a, c)| (*a as i32 - *c as i32).abs())
                .max()
                .unwrap()
                <= 2,
            "no scale means no change at any angle"
        );
    }

    #[test]
    fn deform_scales_the_area_and_stays_premultiplied() {
        let b = render_bgra(PEBBLE_SVG, 80).unwrap();
        let (base, half, wide) = (
            alpha_sum(&b),
            alpha_sum(&deform(&b, 80, 0.5, 0.5, 0.0)),
            alpha_sum(&deform(&b, 80, 1.1, 0.9, 0.0)),
        );
        assert!(
            (half as f64 / base as f64 - 0.25).abs() < 0.03,
            "half size is a quarter of the area: {half} of {base}"
        );
        assert!(
            (wide as f64 / base as f64 - 0.99).abs() < 0.04,
            "1.1 x 0.9 keeps nearly the same area"
        );
        for p in deform(&b, 80, 1.15, 0.85, 0.7).as_chunks::<4>().0 {
            assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
        }
    }

    #[test]
    fn deform_stretches_along_the_given_direction() {
        let b = render_bgra(PEBBLE_SVG, 80).unwrap();
        let extent = |img: &[u8], horizontal: bool| -> u32 {
            let cols: Vec<u32> = (0..80u32)
                .filter(|i| {
                    (0..80u32).any(|j| {
                        let (x, y) = if horizontal { (*i, j) } else { (j, *i) };
                        img[((y * 80 + x) * 4 + 3) as usize] > 128
                    })
                })
                .collect();
            cols.last().unwrap() - cols.first().unwrap()
        };
        let along_x = deform(&b, 80, 1.1, 0.9, 0.0);
        let along_y = deform(&b, 80, 1.1, 0.9, std::f32::consts::FRAC_PI_2);
        assert!(
            extent(&along_x, true) > extent(&b, true)
                && extent(&along_x, false) < extent(&b, false)
        );
        assert!(
            extent(&along_y, false) > extent(&b, false)
                && extent(&along_y, true) < extent(&b, true)
        );
    }

    #[test]
    fn deform_never_panics_on_odd_input() {
        let b = render_bgra(PEBBLE_SVG, 16).unwrap();
        for (sx, sy) in [(0.0, 0.0), (-1.0, 3.0), (50.0, 50.0), (f32::NAN, 1.0)] {
            assert_eq!(deform(&b, 16, sx, sy, 0.3).len(), b.len());
        }
        assert_eq!(deform(&[], 0, 1.0, 1.0, 0.0).len(), 0);
    }

    #[test]
    fn zero_size_is_an_error() {
        assert!(render_bgra(PEBBLE_SVG, 0).is_err());
    }

    #[test]
    fn transform_with_no_change_keeps_the_picture() {
        let b = render_bgra(PEBBLE_SVG, 64).unwrap();
        let t = transform(&b, 64, 0.0, 1.0, 1.0);
        let diff = b
            .iter()
            .zip(&t)
            .filter(|(a, b)| a.abs_diff(**b) > 2)
            .count();
        assert!(diff < b.len() / 200, "{diff} bytes differ");
    }

    #[test]
    fn a_half_turn_mirrors_the_body_through_the_centre() {
        let b = render_bgra(PEBBLE_SVG, 100).unwrap();
        let t = transform(&b, 100, 180.0, 1.0, 1.0);
        assert_eq!(t.len(), b.len());
        let centroid = |v: &[u8]| {
            let (mut sx, mut sy, mut sum) = (0.0f64, 0.0f64, 0.0f64);
            for (i, p) in v.as_chunks::<4>().0.iter().enumerate() {
                let a = f64::from(p[3]);
                sx += a * (i % 100) as f64;
                sy += a * (i / 100) as f64;
                sum += a;
            }
            (sx / sum, sy / sum)
        };
        let (bx, by) = centroid(&b);
        let (tx, ty) = centroid(&t);
        assert!(
            (tx - (99.0 - bx)).abs() < 1.5 && (ty - (99.0 - by)).abs() < 1.5,
            "({bx},{by}) -> ({tx},{ty})"
        );
    }

    #[test]
    fn scaling_down_shrinks_the_covered_area() {
        let b = render_bgra(PEBBLE_SVG, 80).unwrap();
        let area = |v: &[u8]| v.as_chunks::<4>().0.iter().filter(|p| p[3] > 128).count();
        let small = transform(&b, 80, 0.0, 0.7, 0.7);
        assert!(
            area(&small) < area(&b) * 6 / 10,
            "{} vs {}",
            area(&small),
            area(&b)
        );
    }
}
