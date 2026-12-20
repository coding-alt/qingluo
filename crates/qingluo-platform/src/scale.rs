/// Fit (w, h) into max_edge keeping aspect ratio. Never upscales.
pub fn fit_frame(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    if w == 0 || h == 0 { return (w, h); }
    let m = w.max(h);
    if m <= max_edge || max_edge == 0 { return (w, h); }
    let scale = max_edge as f64 / m as f64;
    (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1))
}

/// Map a frame pixel (x, y) to absolute screen physical pixels.
pub fn frame_to_screen(x: f64, y: f64, frame_w: u32, frame_h: u32, origin: [i32; 2], display_size: [u32; 2]) -> (f64, f64) {
    if frame_w == 0 || frame_h == 0 { return (origin[0] as f64 + x, origin[1] as f64 + y); }
    let sx = display_size[0] as f64 / frame_w as f64;
    let sy = display_size[1] as f64 / frame_h as f64;
    (origin[0] as f64 + x * sx, origin[1] as f64 + y * sy)
}

/// Map a 0..1000 normalized point to frame pixels.
pub fn norm1000_to_frame(x: f64, y: f64, frame_w: u32, frame_h: u32) -> (i32, i32) {
    let px = (x.clamp(0.0, 1000.0) / 1000.0 * frame_w as f64).round() as i32;
    let py = (y.clamp(0.0, 1000.0) / 1000.0 * frame_h as f64).round() as i32;
    (px.clamp(0, frame_w.saturating_sub(1) as i32), py.clamp(0, frame_h.saturating_sub(1) as i32))
}

/// Convert frame pixel coordinates to a clamped screen rect (x, y, w, h).
pub fn frame_rect_to_screen(rect: [f64; 4], frame_w: u32, frame_h: u32, origin: [i32; 2], display_size: [u32; 2]) -> [i32; 4] {
    let (x, y) = frame_to_screen(rect[0], rect[1], frame_w, frame_h, origin, display_size);
    let sx = if frame_w == 0 { 1.0 } else { display_size[0] as f64 / frame_w as f64 };
    let sy = if frame_h == 0 { 1.0 } else { display_size[1] as f64 / frame_h as f64 };
    [x.round() as i32, y.round() as i32, (rect[2] * sx).round() as i32, (rect[3] * sy).round() as i32]
}

/// Convert an absolute screen rect (x, y, w, h physical px) into frame pixels.
pub fn screen_rect_to_frame(rect: [f64; 4], frame_w: u32, frame_h: u32, origin: [i32; 2], display_size: [u32; 2]) -> [f64; 4] {
    if display_size[0] == 0 || display_size[1] == 0 { return rect; }
    let sx = frame_w as f64 / display_size[0] as f64;
    let sy = frame_h as f64 / display_size[1] as f64;
    [(rect[0] - origin[0] as f64) * sx, (rect[1] - origin[1] as f64) * sy, rect[2] * sx, rect[3] * sy]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_downscales_long_edge_and_keeps_ratio() {
        assert_eq!(fit_frame(3024, 1964, 1280), (1280, 831));
        assert_eq!(fit_frame(800, 600, 1280), (800, 600));
        assert_eq!(fit_frame(0, 0, 1280), (0, 0));
    }

    #[test]
    fn frame_to_screen_handles_retina_and_secondary_origin() {
        let (x, y) = frame_to_screen(640.0, 400.0, 1280, 800, [100, -200], [2560, 1600]);
        assert_eq!((x, y), (1380.0, 600.0));
    }

    #[test]
    fn norm1000_maps_to_pixels_and_clamps() {
        assert_eq!(norm1000_to_frame(500.0, 500.0, 1000, 600), (500, 300));
        assert_eq!(norm1000_to_frame(2000.0, -5.0, 1000, 600), (999, 0));
    }

    #[test]
    fn rect_maps_to_screen_with_scale() {
        let r = frame_rect_to_screen([100.0, 50.0, 200.0, 40.0], 1280, 800, [0, 0], [2560, 1600]);
        assert_eq!(r, [200, 100, 400, 80]);
    }
}
