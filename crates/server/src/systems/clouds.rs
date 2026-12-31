//! The islands' clouds, sent: a client solves the far ground from the
//! clouds of the islands round its player, so each is sent as the player
//! comes within reach of it. They are drawn off the main thread: a player who
//! comes to land no one has been near has whole continents laid out for it,
//! which takes seconds. Unbuilt: anything that changes a cloud here,
//! which then goes again to every player holding the old one
//! ([`Sent`]); a client takes a cloud that comes changed and solves its
//! island again.

use std::collections::HashSet;

use bevy::{prelude::*, tasks::{block_on, futures_lite::future::poll_once, AsyncComputeTaskPool, Task}};
use common_bevy::{components::Loc, message::{Do, Event}};
use world::island::Cloud;

use crate::resources::islands::Islands;

/// The clouds a player has been sent, by their cells, and the cell the
/// player stood in when they were last worked out.
#[derive(Component, Default)]
pub struct Sent {
    cells: HashSet<(i32, i32)>,
    at: Option<(i32, i32)>,
    drawing: Option<Task<Vec<Cloud>>>,
}

impl Sent {
    /// Whether the land about the player is drawn: until it is, asking which
    /// islands are near it takes as long as drawing them.
    pub fn drawn(&self) -> bool {
        self.at.is_some() && self.drawing.is_none()
    }
}

/// Sends each player the clouds it has come within reach of.
pub fn send(mut writer: MessageWriter<Do>, islands: Res<Islands>, mut players: Query<(Entity, &Loc, &mut Sent)>) {
    for (ent, loc, mut sent) in &mut players {
        if let Some(drawing) = &mut sent.drawing {
            let Some(clouds) = block_on(poll_once(drawing)) else { continue };
            sent.drawing = None;
            for cloud in clouds {
                sent.cells.insert(cloud.cell);
                writer.write(Do { event: Event::Cloud { ent, cloud } });
            }
        }
        let here = islands.cell_at(loc.q, loc.r);
        if sent.at == Some(here) {
            continue;
        }
        sent.at = Some(here);
        let (islands, held, at) = (islands.clone(), sent.cells.clone(), **loc);
        sent.drawing = Some(AsyncComputeTaskPool::get().spawn(async move {
            islands.cells_about(at.q, at.r, common_bevy::relief::rings()).into_iter().filter(|cell| !held.contains(cell)).filter_map(|cell| islands.cloud(cell)).collect()
        }));
    }
}
