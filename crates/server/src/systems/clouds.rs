//! The islands' clouds, sent: a client solves the far ground from the
//! clouds of the islands round its player, so each is sent as the player
//! comes within reach of it. Unbuilt: anything that changes a cloud here,
//! which then goes again to every player holding the old one
//! ([`Sent`]); a client takes a cloud that comes changed and solves its
//! island again.

use std::collections::HashSet;

use bevy::prelude::*;
use common_bevy::{components::Loc, message::{Do, Event}};

use crate::resources::islands::Islands;

/// The clouds a player has been sent, by their cells, and the cell the
/// player stood in when they were last worked out.
#[derive(Component, Default)]
pub struct Sent {
    cells: HashSet<(i32, i32)>,
    at: Option<(i32, i32)>,
}

/// Sends each player the clouds it has come within reach of.
pub fn send(mut writer: MessageWriter<Do>, islands: Res<Islands>, mut players: Query<(Entity, &Loc, &mut Sent)>) {
    for (ent, loc, mut sent) in &mut players {
        let here = islands.cell_at(loc.q, loc.r);
        if sent.at == Some(here) {
            continue;
        }
        sent.at = Some(here);
        for cell in islands.cells_about(loc.q, loc.r, common_bevy::relief::rings()) {
            if sent.cells.insert(cell) {
                if let Some(cloud) = islands.cloud(cell) {
                    writer.write(Do { event: Event::Cloud { ent, cloud } });
                }
            }
        }
    }
}
