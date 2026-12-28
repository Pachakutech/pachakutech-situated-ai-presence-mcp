//! Point and pixel conversion for the Mac panel. Cocoa's origin is the
//! bottom left of the screen. The disc and the marks are top-left pixels,
//! the same space the Linux layer uses.

/// Top-left pixels of a square, in one screen, to a Cocoa frame in points.
/// `screen_x` and `screen_y` are that screen's bottom-left in the global
/// point space. `screen_h_pt` is its height in points.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn cocoa_frame(
    screen_x: f64,
    screen_y: f64,
    screen_h_pt: f64,
    scale: f64,
    left_px: i32,
    top_px: i32,
    side_px: i32,
) -> (f64, f64, f64, f64) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let w = side_px.max(1) as f64 / scale;
    let x = screen_x + left_px as f64 / scale;
    let y = screen_y + screen_h_pt - top_px as f64 / scale - w;
    (x, y, w, w)
}

/// A Cocoa point in one screen, bottom-left origin, to top-left pixels.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn top_left_px(
    screen_x: f64,
    screen_y: f64,
    screen_h_pt: f64,
    scale: f64,
    point_x: f64,
    point_y: f64,
) -> (i32, i32) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let x = ((point_x - screen_x) * scale).round() as i32;
    let y = ((screen_y + screen_h_pt - point_y) * scale).round() as i32;
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::{cocoa_frame, top_left_px};

    #[test]
    fn a_retina_disc_keeps_its_pixel_corner() {
        let (x, y, w, h) = cocoa_frame(0.0, 0.0, 1000.0, 2.0, 100, 40, 220);
        assert_eq!((w, h), (110.0, 110.0));
        assert_eq!((x, y), (50.0, 870.0));
        // The top-left point of that frame is y + height.
        assert_eq!(top_left_px(0.0, 0.0, 1000.0, 2.0, x, y + h), (100, 40));
    }

    #[test]
    fn a_one_to_one_screen_does_not_scale() {
        let (x, y, w, h) = cocoa_frame(100.0, 20.0, 800.0, 1.0, 10, 30, 220);
        assert_eq!((x, y, w, h), (110.0, 570.0, 220.0, 220.0));
        assert_eq!(top_left_px(100.0, 20.0, 800.0, 1.0, x, y + h), (10, 30));
    }

    #[test]
    fn a_click_inside_the_square_stays_inside_it() {
        let (x, y, w, h) = cocoa_frame(0.0, 0.0, 1080.0, 2.0, 400, 200, 220);
        let (px, py) = top_left_px(0.0, 0.0, 1080.0, 2.0, x + w * 0.5, y + h * 0.5);
        assert!(px >= 400 && px < 620, "{px}");
        assert!(py >= 200 && py < 420, "{py}");
    }
}
