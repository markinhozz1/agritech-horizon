//! Client-side GUI overlay drawing helpers for Agritech screens.

use mod_api::DrawContext;

/// Draws the Planter screen overlay (176x166):
/// - Emerald top accent bar
/// - Dynamic growth progress bar/arrow between `[30, 41]` and `[54, 41]`
/// - Live percentage text (`0%`..`100%`) or red `"!"` on invalid seed/soil combo
/// - Fertilizer indicator strip under slot 2 `[152, 38]` (bright active, dim empty)
/// - Cyan Cloche Dome badge above the 4x3 output grid when installed
pub fn draw_planter(
    draw: &mut dyn DrawContext,
    origin: [f32; 2],
    progress_pct: i32,
    has_cloche: bool,
    has_fertilizer: bool,
) {
    let [ox, oy] = origin;
    let pct = progress_pct.clamp(0, 100);

    // Emerald top accent bar
    draw.fill([ox + 6.0, oy + 4.0, 164.0, 2.0], 0xFF4AA838);

    // Background track for progress arrow (x=30..54, y=41)
    let invalid = progress_pct < 0;
    let track_color = if invalid { 0xFF6B2A2A } else { 0xFF3A4A3A };
    draw.fill([ox + 30.0, oy + 41.0, 24.0, 4.0], track_color);
    draw.fill([ox + 50.0, oy + 38.0, 4.0, 10.0], track_color);

    if invalid {
        draw.text("!", [ox + 40.0, oy + 49.0], 0xFFDC6060, false);
    } else {
        // Dynamic filled progress bar/arrow
        let fill_w = (24.0 * pct as f32 / 100.0).round();
        if fill_w > 0.0 {
            draw.fill([ox + 30.0, oy + 41.0, fill_w, 4.0], 0xFF62CC48);
            if fill_w >= 20.0 {
                draw.fill([ox + 50.0, oy + 38.0, 4.0, 10.0], 0xFF62CC48);
            }
        }
        draw.text(&format!("{pct}%"), [ox + 32.0, oy + 49.0], 0xFF404040, false);
    }

    // Fertilizer indicator strip under slot 2
    let fert_color = if has_fertilizer {
        0xFFEAB308
    } else {
        0xFF5A5238
    };
    draw.fill([ox + 152.0, oy + 38.0, 16.0, 3.0], fert_color);

    // Cyan Cloche Dome indicator badge above the output grid
    if has_cloche {
        // Rim base
        draw.fill([ox + 114.0, oy + 14.0, 20.0, 2.0], 0xFF06B6D4);
        // Lower dome body
        draw.fill([ox + 116.0, oy + 11.0, 16.0, 3.0], 0xFF22D3EE);
        // Upper dome crown
        draw.fill([ox + 119.0, oy + 9.0, 10.0, 2.0], 0xFF67E8F9);
        // Glass specular pip
        draw.fill([ox + 121.0, oy + 10.0, 2.0, 1.0], 0xFFCFFAFE);
    }
}

/// Draws the Raised Bed screen overlay (176x166):
/// - Wood-earth top accent bar
/// - Horizontal growth progress bar filling 0..100% between plant and soil slots
/// - Sun-gold indicator pip when `sky_boost` is active
pub fn draw_raised_bed(
    draw: &mut dyn DrawContext,
    origin: [f32; 2],
    progress_pct: i32,
    sky_boost: bool,
) {
    let [ox, oy] = origin;
    let pct = progress_pct.clamp(0, 100);

    // Wood-earth top accent bar
    draw.fill([ox + 6.0, oy + 4.0, 164.0, 2.0], 0xFF8C563C);

    // Progress bar background track
    let invalid = progress_pct < 0;
    draw.fill(
        [ox + 76.0, oy + 40.0, 24.0, 3.0],
        if invalid { 0xFF6B2A2A } else { 0xFF42362E },
    );

    if !invalid {
        // Dynamic filled progress bar
        let fill_w = (24.0 * pct as f32 / 100.0).round();
        if fill_w > 0.0 {
            draw.fill([ox + 76.0, oy + 40.0, fill_w, 3.0], 0xFF4AA838);
        }
    }

    // Subtle sun-gold sky/daylight boost indicator pip
    if sky_boost {
        draw.fill([ox + 104.0, oy + 39.0, 5.0, 5.0], 0xFFF59E0B);
        draw.fill([ox + 105.0, oy + 40.0, 3.0, 3.0], 0xFFFDE047);
    }
}

/// Draws the Crate screen overlay (176x222):
/// - Amber top accent bar
/// - Vacuum status pill in the header (emerald green ON, muted red/gray OFF)
pub fn draw_crate(draw: &mut dyn DrawContext, origin: [f32; 2], collecting: bool) {
    let [ox, oy] = origin;

    // Amber top accent bar
    draw.fill([ox + 6.0, oy + 4.0, 164.0, 2.0], 0xFFD97706);

    // Header vacuum status pill (right side, clear of title text)
    let (bg, border, dot, text_color, label) = if collecting {
        (0xFF1E3A2A, 0xFF22C55E, 0xFF4ADE80, 0xFF86EFAC, "ON")
    } else {
        (0xFF3A2525, 0xFF994444, 0xFFDC6060, 0xFFE5A3A3, "OFF")
    };

    draw.fill([ox + 132.0, oy + 7.0, 36.0, 9.0], bg);
    draw.fill([ox + 132.0, oy + 7.0, 36.0, 1.0], border);
    draw.fill([ox + 132.0, oy + 15.0, 36.0, 1.0], border);
    draw.fill([ox + 135.0, oy + 10.0, 3.0, 3.0], dot);
    draw.text(label, [ox + 141.0, oy + 8.0], text_color, false);
}
