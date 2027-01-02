use bevy::prelude::*;
use qrz::Qrz;
use serde::{Deserialize, Serialize};
use tinyvec::ArrayVec;

use crate::{
    chunk::ChunkId,
    components::{ behaviour::*, entity_type::*, equipment::{Equipment, Inventory, Item}, heading::*, keybits::*, activation::Activation, name::CharacterName, position::Position, resources::*, * },
    moment::Moment,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum Event {
    /// Server → Client: the actor leaves the client, fallen where `died`,
    /// else gone from its sight. On the server's own bus, the entity goes.
    Despawn { ent: Entity, died: bool },
    /// Server → Client: a dead actor stands again at `qrz`, its pools
    /// following. Its own client, which kept its body, moves it there
    /// unseen, stands it, and shows it once it is alive; it left every
    /// other as it fell, and is sent there as any actor coming near.
    Respawn { ent: Entity, qrz: qrz::Qrz },
    /// Server-side only: request to discover a chunk and send ChunkData to client
    DiscoverChunk { ent: Entity, chunk_id: ChunkId },
    /// Server → Client: chunk data (hex chunk, radius 9, up to 271 tiles).
    /// Tiles are ordered by `chunk_tiles(chunk_id)` iteration order — receiver
    /// reconstructs (q, r) by zipping with the same iterator. Per tile: its
    /// ground, type, and the water over it, its surface and the way it
    /// runs, or None where dry. `under` is the tiles beneath those, where
    /// the ground is hollow: each the place of its column in that order,
    /// how it lies there, and what it is. `bends` is where the corners of
    /// the columns a cliff goes by stand, and `decks` the bridges laid over
    /// any, by the same places.
    ChunkData {
        ent: Entity,
        chunk_id: ChunkId,
        tiles: ArrayVec<[(common::grid::Ground, EntityType, Option<common::grid::Water>); 272]>,
        under: Vec<(u16, common::grid::Floor, EntityType)>,
        bends: Vec<(u16, common::corner::Bends)>,
        decks: Vec<crate::resources::map::Decked>,
    },
    /// Server → Client: the client's actor, the game clock `dt` as it was
    /// sent, the world's calendar, which the date, the sky and the weather
    /// are read from (`systems::Calendar`), and where the haven stands.
    Init { ent: Entity, dt: Moment, calendar: crate::systems::Calendar, haven: qrz::Qrz, seed: u64 },
    /// Client → Server: change the world's calendar for everyone. An admin
    /// request, as ungated on the wire as `Teleport`.
    ChangeCalendar { change: crate::systems::CalendarChange },
    /// Server → Client: every setting as it is in force, sent to a
    /// client as it enters and to every client when a hot one changes.
    Settings { settings: crate::settings::Settings },
    /// Client → Server: roll the whole world back `ms` milliseconds, as
    /// the store kept it then: on the calendar where `game`, on the real
    /// clock otherwise. The calendar goes back with it, and the server
    /// stops, to be started again on the world as it was. An admin
    /// request, as ungated on the wire as `Teleport`.
    Rollback { game: bool, ms: u64 },
    /// Server → Client: the world's calendar as it stands, sent to every
    /// client when an admin changes it.
    Calendar { calendar: crate::systems::Calendar },
    /// Client → Server: `dt` milliseconds of input `seq` on the client's own
    /// clock. A new `seq` opens an input; the same `seq` again extends it.
    Input { ent: Entity, key_bits: KeyBits, dt: u16, seq: u8 },
    /// Server → Client: input `seq` closed with the entity here. The client
    /// adopts the position and replays only the inputs still open.
    Confirm { ent: Entity, seq: u8, position: Position, airtime: Air, turn: Turn },
    Incremental { ent: Entity, component: Component },
    Spawn { ent: Entity, typ: EntityType, qrz: Qrz, attrs: Option<ActorAttributes> },
    /// Client → Server: `ent` asks to use `ability` on `target`, a player's
    /// choice the gate checks and never substitutes, pressed `at` on the
    /// game clock as its client runs it. That runs ahead by the trip here
    /// (`Server::lead`), so the press arrives first and is held until then
    /// (`abilities::Pressed`): it is judged as its player saw it, and one
    /// that says a moment already past is judged as it arrives.
    UseAbility { ent: Entity, ability: AbilityType, target: Option<Entity>, at: Moment },
    /// Server → Client: `ent` began using a skill, sent once, whole: what,
    /// on whom, the moment it began on the game clock and how long until
    /// it lands, no time for a skill that takes hold at once. A control
    /// rune's pulse is its own, one for each foe then in its reach.
    Activate { ent: Entity, activation: Activation },
    /// Server → Client: how `ent`'s use of `ability` on `target` ended, for
    /// `damage` where it landed. One for every attack as it resolves, an
    /// activation's, a swing's or a block's return; and for an activation
    /// that ends with nothing done. `dot` marks a wound's tick, shown
    /// apart from a blow, and `critical` a blow that Precision made the more of.
    Resolved { ent: Entity, ability: AbilityType, target: Option<Entity>, damage: f32, outcome: Outcome, dot: bool, critical: bool },
    /// Server → Client: `ent` came down from a fall that took `damage` of its
    /// health.
    Fell { ent: Entity, damage: f32 },
    /// Server → Client: `ent`'s `ability` recharges from `began`, on the
    /// game clock, for `length`, sent once as its activation ends.
    Recharge { ent: Entity, ability: AbilityType, began: Moment, length: std::time::Duration },
    /// Client → Server: ask for the server's game world time, sent `at` on
    /// the client's own reading of it
    Ping { at: Moment },
    /// Server → Client: the answer to a Ping, the server's game world time
    /// as it answered, and `early`, how many milliseconds before its moment
    /// the Ping came: fewer than none for one that came after
    Pong { dt: Moment, early: i32 },
    /// Server → Client: the state a remote entity is simulated from. Sent
    /// when any of it changes and at every tile crossing while moving.
    MovementIntent { ent: Entity, position: Position, heading: Heading, course: Option<Course>, airtime: Air, burdened: bool, sprints: bool, carry: common::mount::Carry },
    /// Server → Client: the entity slides to a standing-height tile under an
    /// ability (lunge, knockback), arriving after `duration_ms`; round the
    /// tile `around` on its ring when given (a flank), else the straight way.
    Displace { ent: Entity, destination: Qrz, duration_ms: u16, around: Option<Qrz> },
    /// Client → Server (Try): put the entity on the ground at `qrz`'s
    /// column, an admin request; its z is unread, the server decides the
    /// height. Server → Client (Do): the entity now stands at `qrz`,
    /// wherever it was, and is drawn there at once.
    Teleport { ent: Entity, qrz: Qrz },
    /// Client → Server: place a party of `size` wild creatures of `kind`,
    /// one that fights (`ActorIdentity::fights_as`), at `level` ahead of the actor `ent`: on the wild side, beyond the range its
    /// pack acquires a target from, a den; or with `engage`, on a side of
    /// its own where it acquires them, as the balance arena sets its teams
    /// apart. Staging a fight is a party, a view of it, then its
    /// opposition engaged on the viewed fighter. An admin request, as
    /// ungated on the wire as `Teleport`.
    SpawnParty {
        ent: Entity,
        kind: crate::components::entity_type::actor::ActorIdentity,
        level: u8,
        size: u8,
        engage: bool,
    },
    /// Server → Client: evict these chunks (tiles + meshes). Server-authoritative
    /// to prevent client/server sync drift on which chunks are loaded.
    EvictChunks { ent: Entity, chunks: ArrayVec<[ChunkId; 64]> },
    /// Server → Client: an island's cloud, as the server holds it now: the
    /// client solves the island from it, and solves it again when the
    /// cloud comes changed.
    Cloud { ent: Entity, cloud: world::island::Cloud },
    /// Client → Server (Try): wear an item from the bag, or take it off
    Wear { ent: Entity, item: Item, on: bool },
    /// Client → Server (Try): take apart a piece from the bag
    Salvage { ent: Entity, item: Item },
    /// Client → Server (Try): better a piece it owns, worn or not
    Upgrade { ent: Entity, item: Item, upgrade: crate::upgrade::Upgrade },
    /// Client → Server (Try): get `on` a mount, or off any where that is
    /// none; the server answers with the actor's `Status`
    Mount { ent: Entity, on: Option<common::mount::Kind> },
    /// Client → Server (Try): have `kind` with it as its second mount; the
    /// server answers with the actor's `Status`
    Second { ent: Entity, kind: common::mount::Kind },
    /// Server → Client: the mounts the character has unlocked, sent to its
    /// owner only
    Mounts { ent: Entity, mounts: crate::components::Mounts },
    /// Server → Client: the experience the character has toward its next level,
    /// and how much it `earned` just now, nothing as it enters, sent to its
    /// owner only
    Experience { ent: Entity, experience: crate::components::Experience, earned: u32 },
    /// Server → Client: the bag, sent to its owner only
    Inventory { ent: Entity, bag: Inventory },
    /// Client → Server (Try): gather what stands in `slot` of the tile the
    /// player meets in column `(q, r)`, which the server finds from where
    /// the player stands (`Map::stood`)
    Gather { ent: Entity, q: i32, r: i32, slot: u8 },
    /// Server → Client: the tile at `tile` now holds `cover`, sent to
    /// `ent`, a player holding the tile's chunk. The whole cover, so
    /// applying it twice or after the chunk's own copy leaves the same
    /// tile.
    CoverChanged { ent: Entity, tile: qrz::Qrz, cover: common::Cover },
    /// Client → Server (Try): build what is next of the bridge the player
    /// faces along from where it stands (`bridge::Bridge::next`)
    Bridge { ent: Entity },
    /// Server → Client: a bridge's deck now lies on each of `decks`, a tile
    /// and how far its surface runs from its level, sent to `ent`, a player
    /// holding a chunk of any. One of a chunk it does not hold is in the
    /// chunk.
    Decked { ent: Entity, decks: Vec<(qrz::Qrz, i8)> },
    /// Server → Client: the den, the hub or the bridge that stands about tile `at`, as
    /// it now is, or None where none does any more. Sent to `ent`, a player
    /// within the far ground's reach of it; whole, so applying it twice
    /// leaves the same.
    Place { ent: Entity, at: Qrz, place: Option<crate::place::Place> },
    /// Server → Client: the loot window `ent` has open, a cell to each
    /// slot of its tile holding what `ent` may take there, or None where
    /// it has none open. Sent to its owner only.
    Loot { ent: Entity, cells: Option<[Option<crate::components::equipment::Lot>; common::TILE_SLOTS as usize]> },
    /// Client → Server (Try): take the pile in slot `slot` of the tile
    /// the open loot window is on, the key pressed, or every pile where
    /// None
    Take { ent: Entity, slot: Option<u8> },
    /// Client → Server (Try): close the open loot window
    CloseLoot { ent: Entity },
    /// Client → Server (Try): drop `lot` from the bag, so many of a stack
    /// or one piece it does not wear, onto the tile the player stands on
    Drop { ent: Entity, lot: crate::components::equipment::Lot },
    /// Server → Client: what `ent` is seen doing at a gather, or nothing
    /// where None. Sent to every client that sees it, so each shows it.
    Activity { ent: Entity, activity: Option<common::gathering::Activity> },
    /// Client → Server (Try): build `construct` on the tile `ent` faces,
    /// from its bag, or take down the construct standing there where None
    Build { ent: Entity, construct: Option<common::building::Construct> },
    /// Server → Client: where `ent` is at home, the tile it stands on at
    /// its hearth, or None where its home is the haven. Sent to its owner
    /// only.
    Home { ent: Entity, home: Option<Qrz> },
    /// Where a player lives, as the server holds it: the home it claimed,
    /// or none.
    Lives { ent: Entity, home: Option<Qrz> },
    /// Server → Client: whether `ent` stands on ground a hub holds, the
    /// ground its fortifications border, as it enters the world and
    /// whenever that changes. Sent to its owner only.
    Sheltered { ent: Entity, held: bool },
    /// Server → Client: what the settler `ent` hailed says of its camp's
    /// wagon, once the camp's line is raised; None where there is no
    /// wagon to speak of. Sent to its owner only.
    Wagon { ent: Entity, wagon: Option<common::building::Wagon> },
    /// Server → Client: the tiles the wagons on the road that matter to
    /// `ent` have come to, stopped or going: those of the hub it lives in
    /// or stands in and those carrying what it loaded, as it enters the
    /// world and whenever they change. Sent to its owner only.
    Stopped { ent: Entity, wagons: Vec<(i32, i32)> },
    /// Client → Server (Try): `ent` looks at the wagon standing on tile
    /// `at`, and loads on it so many of a material from its bag, where
    /// `give` names them, or takes so many of its own off it
    Load { ent: Entity, at: (i32, i32), give: Option<common::Stack>, take: Option<common::Stack> },
    /// Server → Client: what `ent` has on the wagon it looked at on tile
    /// `at`, or None where none stands there in reach. Sent to its owner
    /// only.
    Loaded { ent: Entity, at: (i32, i32), load: Option<Vec<common::Stack>> },
    /// Client → Server (Try): `ent` looks at the storehouse standing on
    /// tile `at`, and moves so many of a material as `moved` says, where
    /// it names any
    Store { ent: Entity, at: (i32, i32), moved: Option<(common::building::Stowing, common::Stack)> },
    /// Server → Client: what `ent` has in the storehouse it looked at on
    /// tile `at`, or None where none stands there in reach, and what it
    /// has on its hub's wagon, None where that wagon is not at home to be
    /// loaded. Sent to its owner only.
    Stored { ent: Entity, at: (i32, i32), held: Option<Vec<common::Stack>>, cart: Option<Vec<common::Stack>> },
    /// Client → Server (Try): `ent` hands `settler` the map in its main
    /// hand and sends the camp's wagon by it to the hub known by the
    /// tile `to`
    Send { ent: Entity, settler: Entity, to: (i32, i32) },
    /// Client → Server (Try): `ent` draws a blank map of the fibre in its
    /// bag, or with `copy` a copy of the map in its main hand
    Draw { ent: Entity, copy: bool },
    /// Server → Client: chunks of map `map`, each drawn down to its
    /// sketch, laid in turn over what the client held of them
    /// (`picture::Atlas::lay`); with them each join of a part that is not
    /// its chunk's main part, each floor under rock and each tile of a bridge, by its sketch's place among these, and each
    /// hub whose hearth stood in them or beside them as they were charted,
    /// with the part of the ground beside it. Sent to `ent`, a player carrying the map:
    /// each chunk once, and again when the map charts it over.
    Charted {
        ent: Entity,
        map: u32,
        sketches: Vec<(ChunkId, crate::picture::Sketch)>,
        links: Vec<(u8, crate::picture::Link)>,
        hollows: Vec<(u8, crate::picture::Hollow)>,
        decks: Vec<(u8, u16)>,
        hubs: Vec<((i32, i32), Option<crate::chart::Node>)>,
    },
    /// Client → Server (Try): `ent` hails `settler`, and with `give` hands
    /// it what its bag holds of what the settler lacks to build with
    Hail { ent: Entity, settler: Entity, give: bool },
    /// A player asks the planners of the hub it stands in what `order`
    /// would do, or to `carry` it out.
    Plan { ent: Entity, order: common::building::Order, carry: bool },
    /// A player raises a fixture of a hub by hand on tile `(q, r)`: its
    /// hitching post, or one of its first tents.
    Raise { ent: Entity, fixture: common::building::Fixture, q: i32, r: i32 },
    /// Client → Server (Try): `ent` opened the plan of the hub it stands
    /// in, or put it away.
    Planning { ent: Entity, open: bool },
    /// Server → Client: the hub `ent` has the plan of open, as it opens
    /// and each time what that shows changes; None where no hub holds the
    /// ground it stands on, and the plan is shut. Sent to its owner only.
    Layout { ent: Entity, layout: Option<common::building::Layout> },
    /// A player asks where raising `fixture` would stand it were it to
    /// name tile `(q, r)`, and the server answers its owner with the tile
    /// it would stand on and how many sixths of a turn it would be turned
    /// (`building::turn`); none where it would stand nowhere.
    Sited { ent: Entity, fixture: common::building::Fixture, q: i32, r: i32, turn: Option<u8> },
    /// Server → Client: what comes of the `order` that `ent` asked after
    /// or asked done. Sent to its owner only.
    Planned { ent: Entity, order: common::building::Order, answer: common::building::Answer },
    /// Server → Client: what the settler `ent` hailed raises next and
    /// still lacks, or None where no settler is near enough to hail. Sent
    /// to its owner only.
    Wants { ent: Entity, wants: Option<common::building::Wants> },
    /// Client → Server (Try): put `ent`'s levels into `pairs` instead
    /// Server → Client (Do): the build `ent` holds now, sent to everyone
    /// who sees it
    RespecAttributes { ent: Entity, pairs: [Pair; 3] },
    /// Client → Server (Try): put `loadout` on `ent`'s bar
    /// Server → Client (Do): the bar `ent` holds now
    SetLoadout { ent: Entity, loadout: crate::components::loadout::Loadout },
    /// Client → Server (Try): `ent` let go of the key of the skill it is
    /// activating, which ends a hold (Momentum's facet)
    Release { ent: Entity },
    /// Server → Client: the skill `ent` has queued behind the one it is
    /// activating, None with none queued (Cadence's core). Sent to its
    /// owner only.
    Queued { ent: Entity, ability: Option<AbilityType> },
    /// Client → Server: put this connection's character in the world. The
    /// server answers with `Init`; a connection already playing is ignored.
    Play,
    /// Client → Server: this connection's world has loaded. Its
    /// character, held out of play since `Play`, steps into the world.
    Arrive,
    /// Client → Server: take this connection's character out of the world,
    /// keeping the connection open to play again.
    /// Server → Client: the answer, once for each asked, on each reliable
    /// channel: what was sent before it is of the world left, and what
    /// comes after of the next one entered.
    Leave,
    /// Client → Server: see the world as the actor `ent`, without control:
    /// the connection's character leaves the world while it views, and
    /// `Leave` then `Play` bring a fresh one back. An admin request, as
    /// ungated on the wire as `Teleport`.
    /// `qrz` is unread.
    /// Server → Client: this connection now sees the world as `ent`, which
    /// stands at `qrz`. On the stream too: the chunks round `qrz` are
    /// streamed anew after it, and the client lets go of every other.
    View { ent: Entity, qrz: Qrz },
    /// Client → Server: this connection's character, out of the world,
    /// takes `look`; a player with none makes its first, called `name`,
    /// which is passed over where the character has a name. The server
    /// answers with `Wearing`, or with `NameTaken` and nothing done. In
    /// the world it is ignored.
    SetLook { look: crate::components::look::Look, name: Option<CharacterName> },
    /// Client → Server: the character `ent` says `line`.
    /// Server → Client: `ent` said it, to whoever holds it and its own.
    Say { ent: Entity, line: crate::speech::Line },
    /// Server → Client: `name` is another character's, or reads like it.
    NameTaken { name: CharacterName },
    /// Server → Client: what this connection's character wears while it
    /// is out of the world, nothing where the player has made none, and
    /// how it looks and is called, none where it has yet to choose. Sent
    /// once the character is recalled, each time it leaves the world and
    /// each time its look is set.
    Wearing { equipment: crate::components::equipment::Equipment, look: Option<crate::components::look::Look>, name: Option<CharacterName> },
    /// Client → Server: lay an outfit on the ground about the actor `ent`,
    /// a set of armour, a weapon and a shield or a buckler the server draws, in
    /// one seed. An admin request.
    SpawnOutfit { ent: Entity },
}

impl Event {
    /// The entity this event is about, where it is about one: the id the
    /// wire exchanges, a client's for the server's and back. Other entities
    /// an event names (an ability's target, an activation's, a blow's) are
    /// its handler's to exchange.
    pub fn ent_mut(&mut self) -> Option<&mut Entity> {
        match self {
            Event::Despawn { ent, .. }
            | Event::Respawn { ent, .. }
            | Event::DiscoverChunk { ent, .. }
            | Event::ChunkData { ent, .. }
            | Event::Init { ent, .. }
            | Event::Input { ent, .. }
            | Event::Confirm { ent, .. }
            | Event::Incremental { ent, .. }
            | Event::Spawn { ent, .. }
            | Event::UseAbility { ent, .. }
            | Event::Activate { ent, .. }
            | Event::Resolved { ent, .. }
            | Event::Fell { ent, .. }
            | Event::Recharge { ent, .. }
            | Event::MovementIntent { ent, .. }
            | Event::Displace { ent, .. }
            | Event::Teleport { ent, .. }
            | Event::SpawnParty { ent, .. }
            | Event::SpawnOutfit { ent }
            | Event::EvictChunks { ent, .. }
            | Event::Cloud { ent, .. }
            | Event::Wear { ent, .. }
            | Event::Salvage { ent, .. }
            | Event::Upgrade { ent, .. }
            | Event::Mount { ent, .. }
            | Event::Second { ent, .. }
            | Event::Mounts { ent, .. }
            | Event::Experience { ent, .. }
            | Event::Inventory { ent, .. }
            | Event::Gather { ent, .. }
            | Event::CoverChanged { ent, .. }
            | Event::Bridge { ent }
            | Event::Decked { ent, .. }
            | Event::Place { ent, .. }
            | Event::Loot { ent, .. }
            | Event::Take { ent, .. }
            | Event::CloseLoot { ent }
            | Event::Drop { ent, .. }
            | Event::Activity { ent, .. }
            | Event::Build { ent, .. }
            | Event::Home { ent, .. }
            | Event::Lives { ent, .. }
            | Event::Hail { ent, .. }
            | Event::Plan { ent, .. }
            | Event::Raise { ent, .. }
            | Event::Sited { ent, .. }
            | Event::Planning { ent, .. }
            | Event::Layout { ent, .. }
            | Event::Planned { ent, .. }
            | Event::Draw { ent, .. }
            | Event::Charted { ent, .. }
            | Event::Wagon { ent, .. }
            | Event::Stopped { ent, .. }
            | Event::Load { ent, .. }
            | Event::Loaded { ent, .. }
            | Event::Store { ent, .. }
            | Event::Stored { ent, .. }
            | Event::Send { ent, .. }
            | Event::Wants { ent, .. }
            | Event::Sheltered { ent, .. }
            | Event::RespecAttributes { ent, .. }
            | Event::SetLoadout { ent, .. }
            | Event::Release { ent }
            | Event::Queued { ent, .. }
            | Event::Say { ent, .. }
            | Event::View { ent, .. } => Some(ent),
            Event::Ping { .. }
            | Event::Pong { .. }
            | Event::Play
            | Event::Arrive
            | Event::Leave
            | Event::ChangeCalendar { .. }
            | Event::Settings { .. }
            | Event::Rollback { .. }
            | Event::Calendar { .. }
            | Event::SetLook { .. }
            | Event::NameTaken { .. }
            | Event::Wearing { .. } => None,
        }
    }
}

/// What an actor uses in a fight: the kit, each skill the same in every
/// build, and the blows. Every skill is filed under the Approach
/// it plays as ([`AbilityType::approach`]), which binds no bar to it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum AbilityType {
    /// A strike, quick to return
    Frenzy,
    /// A strike: one heavy blow, slow to land
    Overpower,
    /// A strike, harder on a target mid-activation
    Punish,
    /// A defence: blocks the next attack and strikes its striker
    /// for a share of it
    Counter,
    /// A defence: clear of a target in its reach, or onto one
    /// out of it, striking as it arrives
    Leap,
    /// A stance: for a while it runs faster
    PerfectStride,
    /// A defence: blocks the next attack and stuns its striker
    Clash,
    /// A defence: steps round its target toward that one's back
    Sidestep,
    /// A defence: drags its target to its user
    Yank,
    /// A strike: a heavy blow that lands only from past its
    /// target's forward faces
    Backstab,
    /// A defence: lunges toward its target
    Pounce,
    /// A strike: a blow that knocks its target back as it lands
    Kick,
    /// A strike: a blow the harder the more of its user's health
    /// is lost
    Defy,
    /// A strike: one heavy blow, quick to land and long to come ready
    Lunge,
    /// A stance: for a while a share of the damage its attacks land
    /// comes back to it as health
    Bloodlust,
    /// A stance: for a while nothing a foe lays on it holds or
    /// moves it
    Brace,
    /// A stance: for a moment each tile it moves adds to its
    /// next skill strike
    Surge,
    /// A stance: for a while every attack from outside its arc is
    /// blocked
    Vigil,
    /// A stance: for a while no foe beyond its reach sees it,
    /// until it attacks, and a skill struck out of it lands harder
    Lurk,
    /// A rune, cut ahead: drags each foe in its reach straight
    /// toward it (`rune::Rune::Drag`)
    Drag,
    /// A wound: a blow that tears one open, the deepest of them
    Rend,
    /// A wound, deeper struck from past its target's forward faces
    Shiv,
    /// A wound, deeper on a target mid-activation
    Skewer,
    /// A wound, deeper on the foe that last hurt its user
    Reprisal,
    /// A wound, deeper on a foe that is held, rooted or slowed
    Maul,
    /// A wound left in passing: its user springs clear as it lands
    Graze,
    /// A rune: blows struck from its reach land harder
    /// (`rune::Rune::Empower`)
    Empower,
    /// A rune: turns each foe in its reach to face it
    /// (`rune::Rune::Distract`)
    Distract,
    /// A rune: pushes each foe in its reach straight away from it
    /// (`rune::Rune::Push`)
    Push,
    /// A rune: hits struck from its reach leave a wound
    /// (`rune::Rune::SharpenedBlades`)
    SharpenedBlades,
    /// A rune: the next skill a foe lands on an ally in its reach lands
    /// lighter, and spends it (`rune::Rune::Ward`)
    Ward,
    /// A blow, the first of a player's swing: an arc before it
    Cut,
    /// A blow, the second, struck close behind a Cut
    Backcut,
    /// A blow, the third and last, struck close behind a Backcut: the
    /// heaviest and the widest
    Cleave,
    /// A blow of a wild dog's: a bite at whoever is before it
    Bite,
    /// A blow of a wild dog's: bites to every side of its front, before it
    /// springs clear
    Flurry,
    /// A blow of a wild dog's: a rush down a line, stopped by the first
    /// body in its way
    Rush,
    /// A blow of a salamander's: its jaws snapped shut on what is before them
    Snap,
    /// A burst of a salamander's: its tail swung round behind it, from one
    /// flank to the other ([`AbilityType::bursts`])
    Swipe,
    /// A blow of a creature that bears arms: a cut across whoever is before it
    Slash,
    /// A blow struck from behind a raised guard: while it winds up nothing
    /// struck at its user from ahead lands
    Riposte,
    /// A burst of a large creature's: the ground ahead struck so hard that
    /// whoever stands on it is slowed
    Slam,
    /// A light blow, after which its user goes round its foe to come at it
    /// from the side
    Slip,
    /// A light blow, after which its user springs clear
    Nick,
    /// A blow after which its user springs clear and hides
    Fade,
    /// One heavy blow at whoever is before it
    Smash,
    /// A press at the moment a blow lands: it stops every blow from ahead
    /// for a moment, on its user and on its side beside it, and leaves its user
    /// open for one where it stops none
    Parry,
}

/// The kinds of skill ([`AbilityType::kind`]): a strike, a blow on a
/// target in reach; a defence, which stops or escapes what is coming; a
/// stance, a while of something on its user; a wound, a blow that leaves
/// damage running on its target; a rune, a while of something on a place;
/// a blow, which names no target and lands on every foe in its sweep, and
/// is on no bar
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SkillKind {
    Strike,
    Defence,
    Stance,
    Wound,
    Rune,
    Blow,
}

/// How far and how wide a blow lands: within `reach` tiles and `half` degrees
/// either side of the way it is struck (`targeting::Ground`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    pub reach: f32,
    pub half: f32,
}

impl AbilityType {
    /// Every ability
    pub const ALL: [AbilityType; 47] = [
        AbilityType::Frenzy, AbilityType::Overpower, AbilityType::Punish,
        AbilityType::Counter, AbilityType::Leap, AbilityType::PerfectStride,
        AbilityType::Clash, AbilityType::Sidestep, AbilityType::Yank, AbilityType::Backstab,
        AbilityType::Pounce, AbilityType::Kick, AbilityType::Defy, AbilityType::Bloodlust, AbilityType::Brace,
        AbilityType::Surge, AbilityType::Vigil, AbilityType::Lurk, AbilityType::Drag,
        AbilityType::Rend, AbilityType::Shiv, AbilityType::Skewer, AbilityType::Reprisal, AbilityType::Maul,
        AbilityType::Graze, AbilityType::Empower, AbilityType::Distract, AbilityType::Push,
        AbilityType::SharpenedBlades, AbilityType::Ward, AbilityType::Lunge,
        AbilityType::Cut, AbilityType::Backcut, AbilityType::Cleave,
        AbilityType::Bite, AbilityType::Flurry, AbilityType::Rush, AbilityType::Parry,
        AbilityType::Snap, AbilityType::Swipe, AbilityType::Slash, AbilityType::Riposte, AbilityType::Slam,
        AbilityType::Slip, AbilityType::Nick, AbilityType::Fade, AbilityType::Smash,
    ];

    /// The number a store keeps the skill by. It is given once: a skill
    /// renamed or reworked keeps it, a new one takes the next never used,
    /// and a removed one's is never given again, or a bar kept with it
    /// holds something else. 1, 3 and 6 were skills the game no longer has.
    pub fn id(self) -> u32 {
        match self {
            AbilityType::Frenzy => 2,
            AbilityType::Overpower => 4,
            AbilityType::Punish => 5,
            AbilityType::Counter => 7,
            AbilityType::Leap => 8,
            AbilityType::PerfectStride => 9,
            AbilityType::Clash => 10,
            AbilityType::Sidestep => 11,
            AbilityType::Yank => 12,
            AbilityType::Backstab => 13,
            AbilityType::Pounce => 14,
            AbilityType::Kick => 15,
            AbilityType::Defy => 16,
            AbilityType::Bloodlust => 17,
            AbilityType::Brace => 18,
            AbilityType::Surge => 19,
            AbilityType::Vigil => 20,
            AbilityType::Lurk => 21,
            AbilityType::Drag => 22,
            AbilityType::Rend => 23,
            AbilityType::Shiv => 24,
            AbilityType::Skewer => 25,
            AbilityType::Reprisal => 26,
            AbilityType::Maul => 27,
            AbilityType::Graze => 28,
            AbilityType::Empower => 29,
            AbilityType::Distract => 30,
            AbilityType::Push => 31,
            AbilityType::SharpenedBlades => 32,
            AbilityType::Ward => 33,
            AbilityType::Lunge => 34,
            AbilityType::Cut => 35,
            AbilityType::Backcut => 36,
            AbilityType::Cleave => 37,
            AbilityType::Bite => 38,
            AbilityType::Flurry => 39,
            AbilityType::Rush => 40,
            AbilityType::Parry => 41,
            AbilityType::Snap => 42,
            AbilityType::Swipe => 43,
            AbilityType::Slash => 44,
            AbilityType::Riposte => 45,
            AbilityType::Slam => 46,
            AbilityType::Slip => 47,
            AbilityType::Nick => 48,
            AbilityType::Fade => 49,
            AbilityType::Smash => 50,
        }
    }

    /// The skill kept as `id`, or none where the game no longer has it.
    pub fn kept_as(id: u32) -> Option<AbilityType> {
        AbilityType::ALL.into_iter().find(|ability| ability.id() == id)
    }

    /// The kind of skill it is, the row it stands in
    pub fn kind(self) -> SkillKind {
        use AbilityType::*;
        match self {
            PerfectStride | Bloodlust | Brace | Surge | Vigil | Lurk => SkillKind::Stance,
            Counter | Clash | Sidestep | Yank | Pounce | Leap | Parry => SkillKind::Defence,
            Rend | Shiv | Skewer | Reprisal | Maul | Graze => SkillKind::Wound,
            Drag | Empower | Distract | Push | SharpenedBlades | Ward => SkillKind::Rune,
            Frenzy | Overpower | Punish | Backstab | Kick | Defy | Lunge => SkillKind::Strike,
            Cut | Backcut | Cleave | Bite | Flurry | Rush | Snap | Swipe
            | Slash | Riposte | Slam | Slip | Nick | Fade | Smash => SkillKind::Blow,
        }
    }

    /// The Approach it plays as, which groups the skills and binds
    /// nothing: none for what no bar holds ([`AbilityType::pooled`])
    pub fn approach(self) -> Option<crate::components::entity_type::actor::Approach> {
        use crate::components::entity_type::actor::Approach;
        use AbilityType::*;
        match self {
            Frenzy | Overpower | Defy | Bloodlust | Rend | Empower | SharpenedBlades => Some(Approach::Direct),
            Backstab | Sidestep | PerfectStride | Shiv | Distract => Some(Approach::Subversive),
            Punish | Kick | Lurk | Skewer => Some(Approach::Opportunistic),
            Counter | Clash | Vigil | Brace | Reprisal | Ward => Some(Approach::Vigilant),
            Yank | Maul | Drag | Push => Some(Approach::Binding),
            Leap | Pounce | Surge | Graze | Lunge => Some(Approach::Fluid),
            Parry | Cut | Backcut | Cleave | Bite | Flurry | Rush | Snap | Swipe
            | Slash | Riposte | Slam | Slip | Nick | Fade | Smash => None,
        }
    }

    /// Whether a player's bar may hold it: every skill but the blows,
    /// and the parry, which every player has
    pub fn pooled(self) -> bool {
        self.approach().is_some()
    }

    /// Whether, of the blows, it is a burst: it comes out of the ground and
    /// not from its striker's body, so nothing stops it and what answers it is
    /// to be off that ground, which is marked while it winds up
    pub fn bursts(self) -> bool {
        matches!(self, AbilityType::Swipe | AbilityType::Slam)
    }

    /// What it lands on, for a blow
    pub fn sweep(self, tuning: &crate::tuning::Tuning) -> Option<Sweep> {
        tuning.blow(self).map(|blow| Sweep { reach: blow.reach, half: blow.half })
    }

    /// The blows of a player's swing, in the order it strikes them
    /// (`activation::Cycle`)
    pub const SWING: [AbilityType; 3] = [AbilityType::Cut, AbilityType::Backcut, AbilityType::Cleave];

    /// Whether it puts up a block (`Status::block`)
    pub fn blocks(self) -> bool {
        matches!(self, AbilityType::Counter | AbilityType::Clash)
    }

    /// Whether it lands only from past its target's forward faces
    pub fn flanks(self) -> bool {
        self == AbilityType::Backstab
    }

    /// Whether it is only a move of its user: a skill a pin refuses
    /// (`Status::is_pinned`)
    pub fn moves(self) -> bool {
        matches!(self, AbilityType::Leap | AbilityType::Sidestep | AbilityType::Pounce)
    }

    /// Whether it lands a blow on a target in its user's reach: a strike
    /// or a wound
    pub fn strikes(self) -> bool {
        matches!(self.kind(), SkillKind::Strike | SkillKind::Wound)
    }

    /// How near and how far, in tiles, it takes a target from an actor
    /// whose own reach is `own`: a blow as far as the actor reaches, a
    /// Yank as far past that as it drags. None for one the gate checks no
    /// reach for.
    pub fn reach(self, tuning: &crate::tuning::Tuning, own: i32) -> Option<std::ops::RangeInclusive<i32>> {
        match self {
            AbilityType::Yank => Some(0..=own + crate::components::tiles(tuning.yank_tiles) as i32),
            ability => ability.strikes().then_some(0..=own),
        }
    }

    /// The rune it cuts, for a rune's skill
    pub fn rune(self) -> Option<crate::components::rune::Rune> {
        use crate::components::rune::Rune;
        match self {
            AbilityType::Drag => Some(Rune::Drag),
            AbilityType::Empower => Some(Rune::Empower),
            AbilityType::Distract => Some(Rune::Distract),
            AbilityType::Push => Some(Rune::Push),
            AbilityType::SharpenedBlades => Some(Rune::SharpenedBlades),
            AbilityType::Ward => Some(Rune::Ward),
            _ => None,
        }
    }
}

/// How a use of an ability ended (`Event::Resolved`).
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Outcome {
    /// It did what it does: a strike landed its blow
    Landed,
    /// Its target's block stopped it whole, with all it carried
    Blocked,
    /// Its target was dead, or out of its reach or its arc, as it resolved
    Missed,
    /// A foe ended its activation with nothing done
    Interrupted,
    /// Its user ended its activation by stepping or turning
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum Component {
    /// Its level, its build and what it wears gives it
    Attributes(ActorAttributes),
    Behind(crate::components::behind::Behind),
    CombatState(CombatState),
    Endurance(Endurance),
    Guard(Guard),
    Equipment(Equipment),
    Health(Health),
    Heading(Heading),
    Loc(Loc),
    Look(crate::components::look::Look),
    Name(CharacterName),
    PlayerControlled(PlayerControlled),
    Side(crate::components::behaviour::Side),
    Status(crate::components::status::Status),
}

impl Component {
    /// Sets this component on `entity`, as the server has it; but for a
    /// `Loc`, which moves what is drawn with it (`movement::do_loc`) and so
    /// is not set alone.
    pub fn insert_into(self, entity: &mut EntityCommands) {
        match self {
            Component::Attributes(v) => { entity.insert(v); }
            Component::Behind(v) => { entity.insert(v); }
            Component::CombatState(v) => { entity.insert(v); }
            Component::Endurance(v) => { entity.insert(v); }
            Component::Guard(v) => { entity.insert(v); }
            Component::Equipment(v) => { entity.insert(v); }
            Component::Health(v) => { entity.insert(v); }
            Component::Heading(v) => { entity.insert(v); }
            Component::Loc(_) => {}
            Component::Look(v) => { entity.insert(v); }
            Component::Name(v) => { entity.insert(v); }
            Component::PlayerControlled(v) => { entity.insert(v); }
            Component::Side(v) => { entity.insert(v); }
            Component::Status(v) => { entity.insert(v); }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Event, Message, Serialize)]
pub struct Do {
    pub event: Event
}

#[derive(Clone, Debug, Deserialize, Event, Message, Serialize)]
pub struct Try {
    pub event: Event
}
