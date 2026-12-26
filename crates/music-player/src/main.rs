//! The desktop's program: the player in a window.

// A release build opens no console window beside its own on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    music_player::run()
}
