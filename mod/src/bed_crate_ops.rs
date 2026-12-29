//! Helpers for Raised Bed sky/daylight bonus and Crate auto-collect toggle.

use agritech_core::{PersistedState, RAISED_BED_SKY_DAY_SPEED_MULTIPLIER};
use mod_api::{LevelRef, ServerHost, Text};

/// Concise status string describing a Crate's auto-collect vacuum state.
pub fn crate_vacuum_summary(collecting: bool) -> &'static str {
    if collecting {
        "Crate auto-collect: ON"
    } else {
        "Crate auto-collect: OFF"
    }
}

/// Flips `state.crates[pos]` (default `true`), notifies the player via
/// `PlayerRef::tell`, and returns the new auto-collect state.
pub fn toggle_crate_vacuum(
    host: &mut dyn ServerHost,
    player_id: u128,
    pos: [i32; 3],
    state: &mut PersistedState,
) -> bool {
    let entry = state.crates.entry(pos).or_insert(true);
    *entry = !*entry;
    let collecting = *entry;
    if let Some(player) = host.player(player_id) {
        let _ = player.tell(host, Text::literal(crate_vacuum_summary(collecting)));
    }
    collecting
}

/// Returns whether the player is currently sneaking/holding shift.
///
/// Uses `PlayerRef::is_secondary_use_active` (Horizon `api = "0.2"`,
/// equivalent to `EntityRef::is_shift_key_down` / `Player.isSecondaryUseActive`).
pub fn is_player_sneaking(host: &dyn ServerHost, player_id: u128) -> bool {
    host.player(player_id)
        .and_then(|player| player.is_secondary_use_active(host))
        .unwrap_or(false)
}

/// Returns `RAISED_BED_SKY_DAY_SPEED_MULTIPLIER` (`1.25`) when the level is in
/// daytime and the block above `pos` can see the sky, otherwise `1.0`.
///
/// Uses `LevelRef::day_time` (ticks modulo 24000 < 12000 for daytime) and
/// `LevelRef::can_see_sky` at `[pos[0], pos[1] + 1, pos[2]]` (falls back to
/// `false` if unavailable or obstructed).
pub fn raised_bed_sky_day_multiplier(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> f32 {
    let is_day = level
        .day_time(host)
        .is_some_and(|ticks| ticks.rem_euclid(24_000) < 12_000);
    let sky_visible = level
        .can_see_sky(host, [pos[0], pos[1] + 1, pos[2]])
        .unwrap_or(false);
    if is_day && sky_visible {
        RAISED_BED_SKY_DAY_SPEED_MULTIPLIER
    } else {
        1.0
    }
}
