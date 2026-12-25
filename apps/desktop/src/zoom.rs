//! Page zoom levels (Ctrl+= / Ctrl+- / Ctrl+0). Pure step logic; the WebView2 call lives in `app`.

/// Zoom levels in the same order as Chromium's, 1.0 = 100%.
pub const LEVELS: [f64; 12] = [
    0.25, 0.33, 0.5, 0.67, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0, 3.0,
];

/// Next level from `cur` for `step` (-1 zoom out, +1 zoom in). `step` 0 resets to 100%.
pub fn next_level(cur: f64, step: i8) -> f64 {
    if step == 0 {
        return 1.0;
    }
    // Index of the first level that is past `cur` in the step direction.
    let idx = if step > 0 {
        LEVELS
            .iter()
            .position(|&l| l > cur + 1e-9)
            .unwrap_or(LEVELS.len() - 1)
    } else {
        LEVELS.iter().rposition(|&l| l < cur - 1e-9).unwrap_or(0)
    };
    LEVELS[idx]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_levels_and_clamps() {
        assert_eq!(next_level(1.0, 1), 1.1);
        assert_eq!(next_level(1.0, -1), 0.9);
        assert_eq!(next_level(3.0, 1), 3.0); // top clamp
        assert_eq!(next_level(0.25, -1), 0.25); // bottom clamp
        assert_eq!(next_level(1.37, 1), 1.5); // off-level value snaps forward
        assert_eq!(next_level(1.37, -1), 1.25); // and backward
        assert_eq!(next_level(2.0, 0), 1.0); // reset
    }
}
