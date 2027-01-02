//! Gathering on the client: G asks the server to gather what the keys
//! act on (`aim`); and the trees of a tile the server changes are
//! stood again.

use bevy::prelude::*;
use common::gathering::Activity;
use common_bevy::{
    components::{
        equipment::Lot,
        position::Position,
        Actor,
    },
    message::{Do, Event, Try},
    summary::mesh_region_lattice,
    summary_mesh::MeshRegionKey,
};

use crate::resources::SummaryMeshes;

/// The key that gathers, or opens a pile.
pub const KEYCODE_GATHER: KeyCode = KeyCode::KeyG;

/// The loot window's keys: take what is looked at, or with nothing looked at
/// everything; and leave it, or close.
pub const KEYCODE_TAKE_ALL: KeyCode = KeyCode::NumpadEnter;
pub const KEYCODE_CLOSE: KeyCode = KeyCode::Numpad0;

/// The digit keys, one to an entry of a row.
pub const ENTRY_KEYS: [KeyCode; 9] = [
    KeyCode::Numpad1, KeyCode::Numpad2, KeyCode::Numpad3,
    KeyCode::Numpad4, KeyCode::Numpad5, KeyCode::Numpad6,
    KeyCode::Numpad7, KeyCode::Numpad8, KeyCode::Numpad9,
];

/// The loot window the local player has open, as the server last said: a
/// cell to each slot of its tile, the digit that looks at it the cell's
/// place, or None where it has none open; and what is looked at in it, by its slot.
#[derive(Resource, Default)]
pub struct LootWindow {
    pub cells: Option<[Option<Lot>; common::TILE_SLOTS as usize]>,
    pub looked: Option<(usize, Lot)>,
}

impl LootWindow {
    /// What is looked at, while it lies where it did.
    pub fn looked_at(&self) -> Option<(usize, Lot)> {
        self.looked.filter(|&(slot, lot)| self.cells.as_ref().is_some_and(|cells| cells[slot] == Some(lot)))
    }
}

/// Asks the server to gather what the keys act on (`aim`) when G is
/// pressed, where G is the key that acts on it.
pub fn request(
    mut keys: crate::systems::help::Keys,
    mut window: ResMut<LootWindow>,
    loading: Res<crate::systems::settlers::Loading>,
    aiming: crate::systems::aim::Aiming,
    claims: Res<crate::systems::building::Claims>,
    player: Query<Entity, (With<Actor>, With<Position>)>,
    mut writer: MessageWriter<Try>,
    mut settling: ResMut<crate::systems::input::Settling>,
) {
    // A view has no character, and nothing to gather with
    let Ok(ent) = player.single() else { return };
    // One open on a storehouse is the storehouse's to work
    // (`settlers::load`).
    let stored = loading.what() == Some(crate::systems::settlers::Kept::Store);
    if window.cells.is_some() && !stored {
        let mut keys = keys.of(crate::systems::focus::Panel::Loot);
        for (slot, key) in ENTRY_KEYS.iter().take(common::TILE_SLOTS as usize).enumerate() {
            if keys.pressed(*key, "Look at the pile in this cell") {
                if let Some(lot) = window.cells.as_ref().and_then(|cells| cells[slot]) {
                    window.looked = Some((slot, lot));
                }
            }
        }
        let looked = window.looked_at();
        if keys.pressed(KEYCODE_TAKE_ALL, "Take what is looked at, or with nothing looked at everything") {
            writer.write(Try { event: Event::Take { ent, slot: looked.map(|(slot, _)| slot as u8) } });
            if looked.is_some() {
                window.looked = None;
            }
        }
        if keys.back("Leave what is looked at, or close the loot window") {
            if looked.is_some() {
                window.looked = None;
            } else {
                writer.write(Try { event: Event::CloseLoot { ent } });
            }
        }
    }
    if !keys.world().pressed(KEYCODE_GATHER, "Gather the tree, boulder or reeds outlined, or open the pile") {
        return;
    }
    let Some((_, aim)) = aiming.aim(claims.lives) else {
        info!("gather: nothing in reach");
        return;
    };
    if aim.acts != crate::systems::aim::Acts::Gather {
        info!("gather: {:?} on {:?} is the interact key's", aim.acts, aim.stands);
        return;
    }
    info!("gather: asking for slot {} of {:?}", aim.slot, aim.tile);
    // The server turns the player to face what it gathers and steps it to
    // where the work reaches, which the input opened behind the press
    // brings back confirmed.
    settling.begin();
    writer.write(Try { event: Event::Gather { ent, q: aim.tile.q, r: aim.tile.r, slot: aim.slot as u8 } });
}

/// What an actor is doing at a gather, as the server says: at its work,
/// looping the work's clip with the tool in hand, or stooped to its pile.
#[derive(Component, Clone, Copy, Debug)]
pub struct Gathering(pub Activity);

/// What an actor placed to be built, while it is not at work on it: it is at
/// nothing, and goes where it likes.
#[derive(Component)]
pub struct Placed(pub common::building::Site);

/// Keeps each actor's gathering as the server says, and drops it when the
/// actor stops.
pub fn do_activity(mut commands: Commands, mut reader: MessageReader<Do>) {
    for message in reader.read() {
        let Do { event: Event::Activity { ent, activity } } = message else { continue };
        let Ok(mut actor) = commands.get_entity(*ent) else { continue };
        match activity {
            Some(Activity::Placed(site)) => { actor.remove::<Gathering>().insert(Placed(*site)); }
            Some(activity) => { actor.remove::<Placed>().insert(Gathering(*activity)); }
            None => { actor.remove::<(Gathering, Placed)>(); }
        }
    }
}

/// Keeps the local player's loot window as the server sends it.
pub fn do_loot(mut reader: MessageReader<Do>, mut window: ResMut<LootWindow>, player: Query<(), With<Actor>>) {
    for message in reader.read() {
        let Do { event: Event::Loot { ent, cells } } = message else { continue };
        if player.contains(*ent) {
            window.cells = *cells;
            window.looked = window.looked_at();
        }
    }
}

/// Has the region standing the trees of each tile the server changed
/// built again.
pub fn apply(mut reader: MessageReader<Do>, mut meshes: ResMut<SummaryMeshes>) {
    for message in reader.read() {
        let Do { event: Event::CoverChanged { tile, .. } } = message else { continue };
        let (mn, mm) = mesh_region_lattice().cell_id(tile.q, tile.r);
        if let Some(state) = meshes.states.get_mut(&MeshRegionKey { r: 0, mn, mm }) {
            state.stale = true;
        }
    }
}
