pub mod action_bar;
pub mod actor;
pub mod animator;
pub mod bag_panel;
pub mod bridges;
pub mod building;
pub mod camera;
pub mod cell;
pub mod far;
pub mod relief;
pub mod character_panel;
pub mod chart;
pub mod character_panel_respec;
pub use common_bevy::skill_text;
pub mod skills_panel;
pub mod closeup;
pub mod combat;
pub mod curve;
pub mod combat_ui;
pub mod compass;
pub mod cries;
pub mod drop_panel;
pub mod equipment;
pub mod equipment_panel;
pub mod fallen;
pub mod aim;
pub mod focus;
pub mod gathering;
pub mod ghost;
pub mod help;
pub mod hiding;
pub mod scene;
pub mod input;
pub mod inspect;
pub mod keycap;
pub mod levels;
pub mod slider;
pub mod look;
pub mod lock;
pub mod loot_window;
pub mod mount;
pub mod mounts_panel;
pub mod movement;
pub mod renet;
pub mod rune;
pub mod nameplate;
pub mod places;
pub mod raising;
pub mod planning;
pub mod pools;
pub mod settlers;
pub mod shortcuts;
pub mod rope;
pub mod status_marks;
pub mod struck;
pub mod swing;
pub mod talk;
pub mod target_frame;
pub mod target_indicator;
pub mod targeting;
pub mod telegraph;
pub mod text_box;
pub mod spine;
pub mod trunk;
pub mod typing;
pub mod ui;
pub mod waist;
pub mod warn;
pub mod world;

/// `from` eased toward `to` by the decay constant `k` over `dt`: the one
/// easing every smoothed value uses. Frame-rate independent, and it never
/// passes `to`, however long a frame is.
pub fn ease(from: f32, to: f32, k: f32, dt: f32) -> f32 {
    from + (to - from) * (1.0 - (-k * dt).exp())
}

/// The decay constant `k`, set to follow a held turn's heading steps at
/// whole pace, scaled to the steps of a turn at `turn_pace`
/// (`Status::turn_pace`): what follows is as far through each step when the
/// next comes, so a slower turn is as smooth. At no pace, `k` itself.
pub fn following_turn(k: f32, turn_pace: f32) -> f32 {
    use common_bevy::systems::movement::{turn_interval_ms, TURN_REPEAT_MS};
    turn_interval_ms(turn_pace).map_or(k, |interval| k * TURN_REPEAT_MS as f32 / interval as f32)
}
