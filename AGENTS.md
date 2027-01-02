# AGENTS.md

Read before changing code. Constraints that prevent known bugs, and the house
style for comments.

Design specs live in the `yasnogames/internal` repo, sibling checkout `../internal`,
`projects/unnamed-hex-tile-mmo/`. This repo carries only what binds the code.
Assets and their generators (texgen, modelgen) live in the private
`unnamed-hex-tile-mmo-assets` repo, mounted here as the `assets/` submodule; its
own `AGENTS.md` binds them.

| Location | Purpose |
|----------|---------|
| `design.md` | Game pitch / north-star |
| `design/` | Technical specs, one per system — `movement.md` covers heading, physics, input timing and remote simulation; `networking.md` covers transport and what crosses the wire |

Check the relevant spec before changing a system, and update it there when
behavior changes. Per-crate guidance sits alongside the crate it governs —
`crates/qrz/AGENTS.md` for the hex coordinate system.

## Making a change

Remove first, change second, add last. Before writing code toward an outcome,
take out what stands between the code and it: a special case, a second path
doing one job, a knob nothing needs. Then bend an existing system to the
outcome in its own vocabulary. Add a mechanism only when neither reaches, and
say in the proposal why neither did.

## Commands

```bash
cargo build
cargo run --bin console            # the admin console: it starts, stops and restarts the server, and shows its metrics and settings
cargo run --bin client
cargo run --bin client --no-default-features --features client/heap  # with where its Rust heap is held on the admin console
HAVEN=<q>,<r> cargo run --bin console  # the haven and the spawn elsewhere, for the server it starts; the viewer's centre follows it too
cargo run --bin music-player       # needs a SoundFont: $SOUNDFONT or ~/soundfonts/GeneralUser.sf2
crates/music-player/android/apk.sh # the same for a phone: target/android/music-player.apk; the script says what it needs
cargo run --bin arena               # archetype v archetype balance, headless; keys in arena/src/main.rs
cargo run --bin arena -- tune screen|balance|show|apply   # searches; bounds in arena/src/tune.toml
cargo run --bin arena -- skills   # the kit and each archetype's cycle as JSON, which the spec site's build runs and draws (`../internal` `site/site.mjs`)
cargo run --bin metrics -- serve   # records the server's and client's published metrics; then `metrics page|stats|snapshot|list|subscribe`
cargo test                         # all tests
cargo test -p common-bevy physics  # specific module
cargo test -p combat abilities

cargo build --release --no-default-features -p console -p server -p client   # optimized; target/release/console starts the server beside it
```

The server keeps the changed world and its characters in the PostgreSQL at
`DATABASE_URL` (`server::plugins::persistence`); unset, in the machine's
own, at `postgres://mmo:mmo@localhost:5432/mmo`, and it does not start
without one. That role and database are made once, as the superuser:

```bash
psql -U postgres -c "CREATE ROLE mmo LOGIN PASSWORD 'mmo' CREATEDB" -c "CREATE DATABASE mmo OWNER mmo"
```

What the dev console asks of the server, a rollback, the calendar, a
party, an outfit, a teleport, a view, it does only for an account marked
an admin's.
A new account is not, the first of a new store among them: the admin
console's Players page lists the players, with the switch beside each that marks
it, and a running server follows at once.

Builds never connect: sqlx checks queries against `crates/server/.sqlx/`,
which `cargo sqlx prepare` (from `crates/server`, `DATABASE_URL` set)
rewrites after a query or migration changes. The store's own tests are
`#[ignore]`d, and each makes a scratch database beside the server's; run
them with `cargo test -p server -- --ignored store`.

A client is the player its key names: `identity` in its data folder, or
`identity-<name>` with `IDENTITY=<name>`, so a second client on one machine
is a second player.

A client finds the server through the login service. One built with `admin`
waits to be told how to connect: *Connect locally* goes to the server last
opened on this machine, or the one on `PORT`, and asks no one. The service is
`crates/login/firebase`, in the Firebase project `yasno-games`:

```bash
cd crates/login/firebase/functions && npm install && npm test
cd crates/login/firebase && npx firebase-tools@latest deploy   # the function and the database's rules
```

Both the build and the function run as the project's default compute service
account, which the organisation grants nothing: it holds
`roles/cloudbuild.builds.builder` and `roles/firebasedatabase.admin` by hand.

The admin console's JOINING switch lets anyone call the `join` service, or no
one, by `gcloud` as `svc-yasno-internal`, which holds the project's custom role
`loginDoor` on that service and nothing else. A deploy leaves all of it
standing; a service made anew needs the role granted on it, and the tag
`yasno-games/anyoneMayCall/yes`, which alone lets a thing past the
organisation's rule on whom to grant to. The account's key is only in the
`gcloud` of a machine that works the door. The organisation bans new keys, so
one is made while `iam.managed.disableServiceAccountKeyCreation` is lifted from
the project, and never written to a file:

```bash
gcloud iam service-accounts keys create - --iam-account=svc-yasno-internal@yasno-games.iam.gserviceaccount.com | gcloud auth activate-service-account --key-file=-
gcloud config set account <your own>   # activating one makes it the active account
cargo test -p login -- --ignored the_door_is_worked   # opens and shuts the live door, or shuts and opens it
```

Players are sent to the server that is the world: the one whose secret, 64 hex
digits in `world-<port>` in the server's data folder, stands as
`known/<secret>: true` in the database. A server without one is joined
locally alone. The whole way in is tested against the live service with no
server up, on the machine that is the world:
`cargo test -p server -- --ignored login_service --nocapture`.

A music-player release is built by request: run the *music-player release*
workflow in GitHub Actions on a commit. It publishes `music-player-v<version>`
for Linux, Windows, macOS and Android, the version read from
`crates/music-player/Cargo.toml`, so raise that first: its major is the number
of the banks' release it plays on (`music::banks::RELEASE`), which a test
holds, and a release on the same banks raises the minor. The Android one is
signed with the secrets `ANDROID_KEY` and `ANDROID_KEY_PASSWORD`: a phone
takes an update only from the key it was installed with, and a lost one ends
the app's updates. A release ships
`GeneralUser.sf2` beside the executable, where `Bank::find` looks for it.
The sampled banks are a release of their own, `music-banks-v<n>`: a `.7z`
the player installs into the user's data folder when it is dropped on the
window (`music-player/src/banks.rs`), and that a phone and the game fetch by
themselves (`music::fetch`). It must hold every file
`music::voices` names; the assets repo's `crates/musicgen/banks/README.md`
says how one is packed.

A client release is built the same way, for Linux and Windows, by the *client
release* workflow, into a draft, `client-v<version>`, that only the repo's
writers see; ticking `publish` makes it public. A version with a hyphen is
marked a pre-release. It ships an `assets` folder beside the executable, where
`client::ASSETS` looks first, holding what the workflow's sparse checkout names
of the assets repo and nothing else: a new folder the client reads is named
there, or a release lacks it. `crates/client/release/` ships beside them, the
game's licence and those of the work of others in it: a part someone else made
is named there and in the credits (`shell::credits`). The libraries' licences
are gathered as it is built (`.github/library-licenses.py`). The workflow reads
the assets repo with a deploy key, the secret `ASSETS_DEPLOY_KEY`.

`rust-toolchain.toml` names one nightly by its date, so a release builds
with the compiler the game is developed on.

Run binaries with `--bin`, not `-p`. Selecting one package resolves shared
dependencies (`syn`, `image`, `winit`, …) with a feature set no workspace-wide
`cargo build` or `cargo test` produces, and a binary's fingerprint records the
dependency set it was linked against, so every switch between `-p` and a
workspace command recompiles the binary.

Bevy links as a dylib by default (`dynamic` feature) so an edit rebuilds one
crate instead of the engine. That dylib carries no bitcode, so it cannot be
linked under the release profile's LTO — every static it owns comes out
undefined. `--no-default-features` drops it; the client also loses `admin`,
which is what a shipping build wants. `-p world` has no Bevy dependency, so its
release builds keep LTO either way.

`Cargo.lock` pins `windows` to 0.62.0, and a bare `cargo update` unpins it:
`gpu-allocator` accepts `<=0.62`, which excludes 0.62.2, while `wgpu-hal`
asks for `^0.62` and takes it, leaving the dx12 backend compiled against two
incompatible sets of D3D12 types. Update a package at a time, and if the
backend stops compiling over `ID3D12Device` or `ResourceCategory`, this is
why.

## Crates

Client-server MMO on Bevy ECS. Authoritative server, client-side prediction,
flat-top hex grid. All crates under `crates/`:

| Crate | Role |
|-------|------|
| `common` | Non-Bevy shared library — the tile grid and the corner rule, the rules of cover, kit and building, metrics, settings, pure data |
| `common-bevy` | Shared Bevy code — components, chunks, physics, messages, map |
| `client` | Rendering, input, networking |
| `combat` | The fight with no networking — activation and recharge, attacks, blocks and interrupts, runes, NPC behaviour, engagements; the server and the arena both install its plugins |
| `server` | Authority, terrain serving, connections; combat's network round it |
| `arena` | Headless balance arena and tuning search over `combat` |
| `world` | The world: islands solved from point clouds and read as tiles, no Bevy |
| `world-viewer` | CLI rendering the world and its islands' clouds to an image, and its ground in 3D |
| `qrz` | Hex grid library — see `crates/qrz/AGENTS.md` |
| `console` | The admin console, a program of its own: a page for each process publishing to its multicast group (`common::metrics`) — server, client (admin builds) — the Control page, which changes the server's settings in the store and starts, stops and restarts the server, and the Players page, which shows who is in the world and what each character has come to, marks the admins and has a character adjusted |
| `metrics-cli` | `metrics`: records what the game's processes publish to their multicast groups (`common::metrics`) and reads it back — snapshots, stats over a window, pages |
| `music` | Music composed from a seed and rendered through a SoundFont — the pieces and their vocabulary; the client composes from it as it plays, `assets/crates/musicgen` checks and proofs it, and its `AGENTS.md` binds the pieces |
| `music-player` | A window playing fresh variations of the chosen pieces as they are composed, a rest between |
| `audio` | Seeded draws, BS.1770 loudness and true peak, WAV and OGG writers — what `music`, `voice` and the assets repo's sound generators stand on |
| `voice` | What an NPC says: a line of English into words of its people's tongue and those into sound, synthesized as asked for; `cargo run --bin voice -- "<line>" --people catkin --mood weary`, or `--cry hurt` for the line, writes one to `proofs/voice/` |
| `login` | How a client finds the server and is let in: where a socket is seen from outside its router (STUN), what each side says to the login service, and the service itself (`firebase/`) |
| `user-data` | Where the studio's programs keep a user's data: one folder rule and nothing else, so the music player builds without `common`'s asset-baking build script |

## Comments and docs

Self-documenting bodies, documented contracts. A better name beats a comment;
an interface still needs its contract stated, because a signature cannot carry
preconditions or valid-call conditions.

**State the constraint, not the decision.** A comment earns its place by saying
something that is true now and would cost time to rediscover — never by
narrating how the code got here.

```rust
// i64 because rstar multiplies dimension spans internally and overflows i32
// on large maps.                                                  // good

// Changed from i32 to i64 during the perf pass after we hit overflow.
//                                                                 // bad
```

Rules:

- No history: no dates, tickets, ADR/SOW references, phase numbers, author
  names, or narration of what the code used to be. Git holds that, and holds
  deleted code — never leave a commented-out block as a record.
- Rustdoc states the contract — what it does, what breaks it. Inline comments
  state the non-obvious constraint. Nothing else gets a comment.
- Inline rationale caps at ~3 lines. Longer means it belongs in the crate or
  module doc, or the code needs restructuring.
- A comment that contradicts the code is worse than no comment. Update it in
  the same commit as the code, or delete it.

Docs describe what the code does. No deviations tables, gaps ledgers, status
checklists, phase plans, or roadmaps. If something is unbuilt, say so in one
line inline.

## Invariants

INV numbers are allocated here and nowhere else. Code cites one to say which
rule it upholds; a doc comment that mints its own number collides silently.

**INV-001 — The far ground is for drawing.** The far ground
(`client::systems::relief`) and whatever is read from it are rendering
only. Physics, movement, and pathfinding read the `Map`.

**INV-002 — InputQueue non-empty.** Every input queue holds ≥1 entry.
Violations panic.

**INV-003 — An attack resolves once, where both then stand.** Every strike
and blow lands through `combat::abilities::Abilities::attack` as
its activation ends, a dive as it lands, which on the server is at once:
reach, arc (`Abilities::lands`, a blow's sweep `abilities::blow`), block,
parry and interrupt are judged then and nowhere
else, and nothing of a skill with an activation lands at its cast. A second path that
applies damage skips the block and the miss.

**INV-004 — Chunk spatial authority.** The chunk system is the spatial
authority. Never filter or classify cells by raw `wx/wy` as a substitute for
chunk marking. Two spatial authorities produce bugs.

**INV-005 — Server-authoritative eviction.** The server decides which chunks a
client drops and says so with `Event::EvictChunks`; the client never evicts tile
data on its own. `server::systems::actor::do_stream` diffs
`calculate_visible_chunks(new_chunk, FIXED_STREAM_RADIUS)` against
`VisibleChunkCache.sent`; `client::systems::renet::read_stream` lays the
chunks, what changes on them and their eviction on the map in the order they
were sent, which is why all three go on `Channel::Stream`. A view turned to
an actor is said there too (`Event::View`), and leaves the client the chunks
round it alone. One
authority prevents drift over which chunks are loaded. The far ground is
the client's own solve of the clouds the server sends
(`server::systems::clouds`, `Event::Cloud`): it solves each island as the
server does (INV-010, `client::systems::far`), draws each from its own
tiles (`client::systems::relief`), and lets go of one whose land lies
past the reach.

**INV-006 — The far ground is the tiles' own surface.** An island past
the tiles is one surface of its own tiles (`common_bevy::relief`): its
regions merged and their outlines thinned only under a tolerance that
grows from nothing at the tiles' edge, every corner placed by the corner
rule (`common::corner::meet`). Through the strip the edge moves in before
an island is drawn again, every tile is drawn by the tile mesh's own
drawing of it (`common_bevy::summary_mesh::Tiles`), its corners bent as its
are (`common::corner::Bend`),
and nearer than that nothing is: the two are one surface wherever one
hands over. What is drawn is the skin of the rock and not its top alone: a
floor under rock and the rock over it are regions as the open ground is,
and what an edge of one goes on to is `Skin::across`'s to say, which gives
every edge two sides or the skin gapes. A hollow is closed whole, and only
once it is narrower than the tolerance. A river or a lake is regions of its
own, drawn as water, and
water and ground never merge into each other. A corner of an outline is
kept or not for both regions it bounds, and lit as one for both: a top by
all the ground a walk apart there, a wall by `surface::banded` as a tile's
face is. A second rule for a far height opens a seam where the tiles hand
over, a corner decided per region opens a gap, a region or a wall lit by
itself stands out from the next in hard stripes, and a bank merged over
its river buries it.

**INV-007 — Client-timed input is credit-bound.** Every millisecond of
player physics the server runs came from a `Try::Input` the client timed,
accepted by `server::systems::input::InputGuard` against a credit that
refills from `Time<Real>` and is capped. The server never times a player
input itself and never applies one that was not accepted. Refilling from the
virtual clock would let one long server frame clamp every honest client.

**INV-008 — Player changes are laid over every tile built.** A tile is its
generated cover with what players changed laid over it. The server builds
every tile for the map and the wire, and takes it through `laid_over`:
`server::systems::gathering::WorldChanges` in `actor::merge_and_pack`. The
client keeps no change of its own: a chunk comes with its changes in it, and
a later one comes behind it on the same stream. The far ground is the
world as generated, and of what changed takes only the ground of the hubs
and dens it is told of. Where changes are kept, a chunk is built only
once `WorldChanges::holds` it, its kept changes recalled. A path that
skips either serves the tree a player felled.

**INV-009 — The world is read as tiles.** Outside `crates/world`, the
game reads the world through `World::tile` (the server's `Islands`): a
tile, whole, its ground, what is under it, its water and its cover; and
`World::habitat`, what its ground is to a den. No caller works the ground out by a rule of its own or reads the
solver's parts for what a tile already says. An island as solved
(`World::island`), its cloud and its ways, is for drawing the world from
afar and for the world viewer; whatever stands, moves or is kept reads
tiles.

**INV-010 — The world solves the same on every machine.** The client
and the server each solve the world, and a tile must be the same tile on
both. Arithmetic, square roots and rounding are exact everywhere; what a
machine's own library works out is not, so the solver takes a sine, a
cosine, an angle or a length only through `common::exact` and never
`powf`, `powi`, `ln`, `exp` or `hypot`. Nothing in a solve follows the
order a `HashMap` or `HashSet` gives. `world::tests::the_world_has_one_fingerprint`
holds the world's fingerprint: a change to how the world is solved sets
it again, and a machine that gives another solves another world.

## Patterns

**Position and movement.** `Position { tile: Qrz, offset: Vec3 }` is
server authority; `VisualPosition` is rendering interpolation only.
`WORLD_POS = map.convert(Position.tile) + Position.offset`; the offset may
leave the tile, and `Position::rebase` moves it onto the tile it `reached`
— on the server in `actor::update`, on the client in `movement::do_loc`.
Which tile a place is in is `Map::tile_at`'s to say, by the tiles'
outlines; `convert` rounds to the hexagon, which by a cliff is not always
the tile, and puts what asks it in the rock or over the edge.
Movement is `Heading` (24 bearings) × speed × dt in
`movement::calculate_movement()`, the canonical physics;
`physics::steer()` is a thin wrapper for NPCs. Turning is physics too: a
held turn key steps the heading once per `TURN_REPEAT_MS` of input time
at whole pace, slower as `Status::turn_pace` falls and never at none, inside
the same loop, with `Turn` carrying the clock, so the wire carries
keys, and no heading but the one a locked player faces (**The lock**). The result must not depend on how dt is
partitioned — no per-call smoothing, no per-step constant unscaled by dt —
because an NPC, a remote player and a player's own replay each run it in
slices of their own.
Inside a tile it may enter, a player's pill goes round the footprint of
each solid object above its waist, each as wide and as tall as it is
drawn from the shared forms (`movement::footprints`,
`common::cover::TreeForm`), while its feet are under the object's top;
over it, it passes, and comes down on the top as on ground
(`Walker::footing`). A full tile keeps out feet by the same tops, and
one that is built on keeps them out at any height, but a blockade a
wild creature's no higher than its points. Anything else walks
through. A walk is held off a tile that refuses it at the lines round that
tile's own outline (`Outline::grown`), never at a line of the tile it is
in: those end with the tile, and where a bent wall runs on into the next
the two part by a hair and the walk catches between them. The slide on the circle is solved in closed form
(`movement::round`), never stepped, and ends where it meets the next
circle or a face of the tile, so it holds to the same rule. What changes
how a body moves, an edge walked off, a landing, a top cleared, ends the
sub-step on the first whole millisecond past it, as a call may end on any.
What an actor is doing off the ground is one state, `Air`: grounded,
crouching for a jump, rising, falling by its age, which is under nought on
the way up from a bouncer (**Bouncers**), dashing along a bearing
for its time, striding over a gap (**Slinking**), or gliding, which
sinks at one rate and carries it ahead whatever it holds. A crouch is on
the ground (`Air::held_up`) and in the jump (`Air::airborne`) at once:
it runs on for its length at the share of its pace it keeps, settings for
two legs and for four, and one that runs off an edge before it is out
rises from there. The jump
key is a press, and a press acts once, as the input carrying it opens
(`movement::press`), on the server and in the client's replay alike: a
jump from the ground, a glider opened or let go in the air, a dash
(`movement::dash`), which the server takes only where it is paid for. A press
applied per message toggles a glide as many times as its input has
messages. A rider that opens one is off its horse by the same press, so
a press leaves a status as well as an air, and a replay carries both
from each queued input to the next, and from piece to piece, since a
bouncer throws a rider off part of the way through one (**Bouncers**).
A dash runs on into a sprint (`Turn::sprint_ms`), which the physics keeps
while the walk has a way to go and for `SPRINT_LAPSE_MS` without, and ends at
a glide, and as its player is struck, strikes or parries, but for a build of
Flow's, which goes on through its own doings (`KB_HALT`). Through a blow or a
skill of its own (`KB_EASE`) a player goes at the share of its pace its build
keeps (`ActorAttributes::pace_kept`), none for any but Flow's: the client says
both with its keys, and both sides make the same of them (`KeyBits::keeps`,
`KeyBits::halts`). It goes with the turn,
confirmed with each input,
and is no status: the server's word of a status comes late, and one of a
sprint that has ended would end the one begun since. A blow that lands ends it
on the server (`input::break_sprint`).

**Mounts.** What a player rides is `Status::mounted`, a `common::mount::Kind`,
and all of how it goes is that mount's to declare (`Kind::ride`): its speed,
its turn, its momentum where it has any, and the body that carries the rider,
where it has one. The physics reads those and never which mount it is, so a
new one is a row there, its settings and how it is drawn. What has a rider
off it is the mount's too (`Kind::ends`). A player has a first mount, got on
from the ground, and a second, `Status::second`, got on and off by the jump
key in the air (`movement::press`): a glider, which is a state of the air
(`Air::Gliding`), or skis, which take up the speed it went at. A hit has it off
any and on no second for as long as a fall that takes half its health
(`Status::shake`, `movement::shakes`): the server lays that on its status, and
each side lets go a glider by it as an input is run (`movement::shaken_off`), so
news of it opens an input (`input::Carried`). What a fall takes is the server's
alone (`movement::hurt`), read off how old the fall was as it ended
(`MovementOutput::fell_ms`). Where a piece
of input leaves a rider is asked after each (`movement::settle`), on both
sides, so skis come off on ground with no snow; snow is told in whole levels
(`weather::snow_level`), since the two sides' clocks are a little apart. One with momentum
carries its rider by the speed it has gathered, `Turn::carry`, confirmed with
the turn and replayed as a sprint is. That speed is whole numbers alone, so it
is the same on every machine; a float in it, or a rate read off a clock, has
the two sides part. It holds for a beat (`mount::BEAT_MS`), and a sub-step
ends with the beat, since a walk is solved at one speed; what the ground gives
is read only as a beat ends. In the air it holds. One
that comes fast over ground that falls away, a crest, a ramp's end, the edge
of a slope, leaves it the way the ground went (`Carry::lifts`,
`movement::launched`): a fall from before its top, as a bouncer's throw is, so
nothing new flies it. Off a climb its speed is shared between up and ahead
(`Carry::flies`), or the ramp would add some. It comes down by what of its fall lies along the
ground (`Carry::lands`), a jump off ground it climbs rises longer
(`Walker::springs`), and for a moment after the ground is gone unasked a press
is still the jump. What of them a character has unlocked is its
`Mounts`, kept with it, and nothing else names one it has not. Unbuilt: how
a player unlocks one, an admin's has them all; and a skier's poles.

**Clear of rock.** Where an actor is drawn is its place but beside rock: a
body has a radius (`ActorIdentity::radius`), half its trunk's width as its
mesh has it and an upright one's no less than a person's, and is drawn off
rock by it, at its middle and, on four legs, by circles that reach its
nose and its rear (`movement::room`, `components::Clear`). It comes there
as it goes, or at a drift where it was let down beside rock, so one that
steps off an edge is clear of the wall under it before it is down. The
physics knows nothing of it and is not to: a walk held a radius off a wall
jams where two tiles read that differently and in the ways a bent cliff
leaves narrower than a body, and pushed out from it as it goes it comes to
another place as its time is sliced. So what an actor does is asked of its
`Position`, and only what is drawn on it, of its `Transform`.

**Four legs.** A body on four legs stands by two points
(`common::body::Frame`): its position, `body::NOSE` behind its nose, and
its hind legs, as far in from its rear. The trunk trails the position
(`movement::trailed`), its bearing kept in `Turn::trunk`, confirmed with
the heading, so the physics and the drawing have the hind legs in one
place; other actors' are not sent, since a trunk comes to lie the same
from any start (`components::Lies`). The walk carries the end that goes
first as a point of its own (`Walker::lead`, `Faces::led`), the nose
ahead and the rear, along the trunk, backing, held by the faces of the
tile it is over as the position is by its own. The end behind is held by
nothing, and neither are the sides, or it would go through no way a tile
wide, whose narrowest is one side. A turn is never refused: a nose turned
into a face is stepped back out of (`Walker::past`), off no edge and with
the rear into no other, and a rear turned into one backs no further.
Either point on the ground holds the body up. With its position past an
edge and its hind legs short of it (`movement::hangs`) it is grounded,
level with the edge, though its tile is the one below: it may press a jump
there, a step is judged from the floor its hind legs are on
(`Walker::hind`), and a creature goes on until it is down, or it would be
fought on the wrong tile. It goes on by its way: straight on, whatever stands
before the ledge would hold it there. The client lays the trunk
(`systems::trunk`) and its tilt over the clip and takes them off again before
the clip goes on.
How far the back, the neck and the head turn is the rig's to say, `turns`
on the root of the body's file, about the upright: a neck that stands up
twists more than it bends, so its stated bends are no measure of it. A
body that stands while its trunk comes round steps by its `turn`, which
declares how far a cycle turns it to its left, and is played backward to
its right.

**Long bodies.** One longer than a tile (`behind::is_long`) lies on its
`Loc`, where its front is, and the tiles that came over
(`components::behind::Behind`): it follows its front as a snake does, so
no part of it is in rock or over a drop its front did not take. Its tiles
are worked out from the changes of `Loc` and nothing else, on the server
(`combat::actor::lie`) and by each client as it is told of one
(`movement::do_loc`), and are sent only to a client that meets it and where
`Loc` went otherwise than by a step. A second record of where a part of it
is, or a tile read off how it is drawn, parts the two sides, and a player is
stopped by what is not there. How many it lies on goes by its length along
the way, faces counted, so `Behind::lies` is asked and no number assumed;
what it keeps past those is for backing. It steps straight on or a sixth of
a circle to either side (`path::goes_on`) or back onto the tile it last
left, which carries all of it back: it never turns on the spot, and a search
for it opens a tile once for each way into it and starts from every tile it
may back onto. So it brings each blow of its cycle to bear by going to where
that lands from how it would lie (`chase::lands`, a `trail::Goal` with a blow),
round every body shut to it (`Climb::round`), and one it has not brought to bear
in `Tuning::seek_secs` it passes over. A way is of the tiles it is to lie on, so
it cuts no corner of another (`Body::step_toward`), or it comes there
lying otherwise and the blow misses. It comes round by the ground it covers and
not by the turn clock (`physics::steer`), a sixth of a circle to a tile, and
looks along its way past the next tile (`Body::rounds`): turned as others are,
it crosses a tile in less time than it turns for the next, and stops at every
bend. A step it has begun it goes through with, wherever its foe has gone since
(`Trail::lead`), or it sways with every step of that. It is drawn
along the line through its tiles (`systems::spine`), every joint on it, faces
and all, so whoever sees it has it lie the same: off the rock by its own
height, and round each edge as its joints let it (`spine::Curve`). It is where
that has it however fast its front goes: only what the curve comes to be at
once is gone over to in time, since an easing trails what moves, and at a run
that is half a body into the rock. From its withers on, the neck and the head
go by where it faces.

**Slinking.** A body lower than half as high as its fore and its hind legs are
apart slinks (`body::Frame::slinks`), and clings to what it goes over
(`movement::clings`); every body longer than a tile does, and no other, since
only such a one is drawn on a face. A face lower than the two points it stands
by are apart is ground to it, stood on edge, and a blockade is ground as high
as its points. It goes up a face its way leads into and down one it leads
over, at its pace, and stops part of the way as anywhere (`Walker::clung`), so
it never jumps, and which face it is on is read from where it stands and kept
nowhere. Its feet are over the lower tile until it is up, so its `Loc` is that
tile's all the way. On a face it covers no ground, so what reads its motion
for its way is told that instead (`MovementIntentState::course`). It cannot
double back up and down any more than it can to a side: come down a face it
goes along the ground for twice its own height before it goes up one
(`path::Room`). So down a hole a tile wide it goes only for a foe there, its
front down the wall until its jaws are at the foe's head (`movement::HANGS`),
strikes nothing before it is (`movement::left_to_hang`), and backs out. What it can
slink through it does, and where it cannot, too deep or too narrow, it is
stretched across (`Air::Striding`) if less of it would hang over than lie on
the ground: level from edge to edge, its `Loc` and the tile behind it
(`Behind`) at the level it goes over at and no floor of theirs.

**Bodies.** Where a body lies is one read, `bodies::Lain`: its `Loc`, and of
one longer than a tile the tiles behind it. Whether it is in the way, in
reach, struck or targeted is asked of those, and a read of its `Loc` alone
knows only its front. In a fight a body shuts them all to the other side's
feet (`common_bevy::systems::bodies`), and to nothing else of theirs: it takes
no hit for another, and hides none from being targeted.
Whose it is shut by is read once a frame into `Held`, on the server and the
client, and by nothing else; feet take it as `MovementInput::shut`, beside
the ground and never read from the tree inside the physics. The client keeps
the tiles shut with each piece of input it sends (`resources::Piece`), or a
foe that comes to stand where the player has since walked would stop the walk
there again as it is replayed. The two sides see a foe step at different
times, so a player against a moving foe may be put right by a `Confirm`: that,
and a blow that ends its sprint, are corrections that are no fault. Floors are compared and never levels: on a
slope a body's level is the one its feet round to. A creature's foe is
whichever body stands before the one it chases (`bodies::hider`, which
`chase::chase` alone asks), so nothing
keeps a list of threat.

**Blows.** A blow names no target: it lands on every foe in its sweep
(`AbilityType::sweep`). A player's blows and its skills keep it where it stands
until they land, but for a build of Flow's (`Activation::roots`): the client
sends no way to go meanwhile, and the server heeds none but within `SETTLE` of
either end, where the two have it a little apart. Behind each blow of a swing it
rests, and goes as it will, or one kept up would hold it for good. A tile is in
a sweep whole or not at all, by its middle. Who a parry saves is asked of a
blow once, for everyone it lands on (`blow::parriers`), since one saves its
user's side round it and a guard is drained once by it. A burst
(`AbilityType::bursts`) is
stopped by no block, so its ground is marked (`client::systems::telegraph`)
by the rule it lands by: what any blow covers, and from where, is
`targeting::Ground`'s to say, on the server and the client. An actor strikes its blows in a cycle
(`activation::Cycle`), a player's swing and a creature's own alike, and
which comes next is the cycle's whatever is asked for. A creature strikes
nothing else, and nothing in it weighs a blow or a step: it goes by the
shortest way to where it strikes from (`chase::chase`). A new creature is a
cycle, and what is new in one is a blow. A creature's goes on past a blow it lost or could not bring to bear
(`Cycle::pass`), and only a player's starts over. It strikes when its foe is on
the blow's ground, and a burst when anyone is (`behaviour::catches`), and is
turned to that foe as it winds up until `Tuning::set_secs` before it lands
(`chase::chase`): by where the foe is and not by where it has seen it
(`perception::Sight`), which is late.
Its cycle is its kind's (`ActorIdentity::cycle`), its own or its
archetype's. What a blow does beside striking, a spring clear, a step round
its foe, a slow, a guard up through its wind-up, is the blow's
(`abilities::blow`), and what moves its user stops at a foe's body. One that
hides comes out of it as it winds up its next, or its blow would warn no one.
The client
starts its own player's blows and parry itself (`input::strike`), as an
`Activate` it tells itself from the moment of the press: the server's of the
same moment then starts nothing over (`combat::Heard`), so both must work the
moment out alike, in whole milliseconds (`moment::lasting`). So what a swing is
rested from goes by nothing its client does not know: its player's own
attributes (`damage::rests`), and no foe's.

**The clock's lead.** A client's clock runs ahead of the server's
(`Server::lead`) by the trip there and a margin its pings hold, and the
server holds a press until its moment (`abilities::Pressed`). So what a
player does at a moment is there before it, and a parry and a step are both
judged as it saw them. Anything stamped by `Server::now` is on that clock; a
press stamped with a moment past is judged as it arrives, or a client could
answer a blow that has landed.

**The lock.** Which foe a player is locked on is the client's alone
(`client::systems::lock`), and while it is, the player faces that foe at
once. The two sides see a foe at different places, so the client says the
heading and neither works it out from the foe: it goes with the keys
(`KeyBits::faces`), a new input as it changes, and both take it before each
piece of the input runs (`KeyBits::faced`). The turn keys do nothing
meanwhile.

**Render origin.** The client draws about `client::resources::RenderOrigin`,
a tile near the player at `z = 0`. A rendered position is
`map.convert(tile − origin.tile) + offset`, never `map.convert(tile) − origin`:
the tile difference is exact, so the offset keeps its precision however far
out the world is, where a world vector tens of thousands of units out keeps
only millimetres and an actor's joints shake on screen. `rebase_origin` moves
it in PreUpdate and shifts every root `Transform` and `VisualPosition` in the
same pass. `Transform`, `VisualPosition` and the shaders' world position are
rendered coordinates; `Position`, `Loc`, the `Map`, the region lattice and the
wire are world. Cross at the read with `origin.render*` and `origin.world`, as
`camera::update` and `world::update_terrain_cut` do: a system that reads the
actor's `Transform` for the map has the origin to add.

**What changes as one walks.** It is never in a material: a changed one has
every mesh that wears it measured, specialised and queued again, which for
the ground is all of it, every frame. The bands' cuts and the tile the
ground is drawn about are in one buffer that every ground and water material
binds (`resources::GroundCuts`), which is written and changes none of them.
Nor is it in an `Image`, which is copied and sent whole as anything in it
changes: a reading of the land's shade writes over the layers it found
otherwise (`horizon::Written`). And what is too much for one frame is cut off
the main thread into what is not: an island drawn again goes up in pieces,
hidden, and is shown whole (`relief::Landing`).

**What the interface writes.** A `Node`, a `Text` or a resource whose readers
ask `is_changed` is written only where it comes to be another. The engine
takes any write for a change: a node is laid out again with all above it, and
a text shaped again, though each says what it did. What stands over an actor
is put there by `combat_ui::stand`.

**Client-side prediction.** `InputQueue` distinguishes local from remote
players. `input::update_keybits` pushes a new `seq` at the front on any key
change, `input::tick` attributes the fixed tick to the front and puts it on
the wire, the server's `input::apply` runs exactly that dt and answers
`Event::Confirm` with its `Position` and `Turn` when the seq closes, and
`input::do_confirm` pops the back by `seq` and adopts them.
`movement::predict_local_player` replays the queue from `Position` and `Turn`
into `VisualPosition` and `Heading`. The two come to the same place to the
bit, by doing the same sums: the client keeps each piece it sent
(`Queued::sent`) and replays those and never their total, both run a piece
through `common_bevy::systems::movement::advance`, which moves the position
onto its tile as it ends, and the physics takes a sine or a power only
through `common::exact`. A replay of other pieces rounds apart, and off an
edge a millisecond apart. Remote entities run the same physics in
`movement::simulate_remote`, from the moment they are met, standing: the
physics is what puts an actor on the ground. A `MovementIntent` says where a
tick of the server's left one, so it is brought there over the tick after
(`components::Told`) and goes on from there. Put there at once it leaps by a
tick's walk as it sets off, and is drawn back by one as it stops, having run
on until it was told. So what is drawn of any other is a tick behind the
server, its `Loc` ahead of it by as much.

**Keys.** Who has a key is one order, front to back, of everything open
over the world (`client::systems::focus`): the line being typed, which has
every key, the dev console, the shell's screens, the panels, the last opened
first, and the world behind them all. Each says which keys it takes (`focus::Takes`), and a
press is the first's that takes it, whether or not it does anything with it.
Every read is as one of them, `Keys::of(panel)` or `Keys::world()`, and asks
the order; a reader that looks at what else is open for itself, or clears a
press so that another misses it, decides by which system runs first. The
order is settled once a frame (`focus::track`), so a press that shuts a panel
is not the next one's too. What opens over the world is named there, or its
keys move the player.

Every key a player presses is read through
`client::systems::help::Keys`, which takes what the key does: held Right
Alt turns a press into that statement beside the cap naming the key
(`keycap::Names`). A cap is drawn only from a `keycap::Cap`, made by
`cap!` or `caps!` where the compiler evaluates it, so a key with no
name for a cap does not build. A panel chooses on a row's key and does
on Enter; how many of a stack is asked by `drop_panel::Choosing` and
drawn by `drop_panel::spawn_entry`, wherever it is asked. A panel is
left by `Reader::back`, 0 or Escape, a step at a time, and Escape opens the
menu only where none is open; a panel that reads its own close key leaves
Escape to nothing. A key nothing else on screen names has
its sign and cap in the column of `systems::shortcuts`. A panel says
what it can in signs from the glyph font and pictures, not words. Only the dev console reads raw `ButtonInput`, once
the order gives it the keys, and has no help. Text is read as letters, by
`typing::Typed`.

**The text box.** What is said and what the fight does are two logs of one
box (`client::systems::text_box`). `shell::menu::route_keys` gives it its
keys, so Escape shuts what is on top. A command is a word in `asked`. A line
is a `speech::Line`, and what is none does not read off the wire. The player
is `(With<Actor>, With<PlayerControlled>)`: the camera is an `Actor` too.

**Lettering.** The interface's look is the Interface Art Spec's,
https://claude.ai/artifact/RBTrcMgxNLFAvwmNeitCZM, an art board as the skill
icons have: the board is changed first, and holds the sizes, the colours and
what a panel is built of. Its sizes are those of a window 1080 high, and
`ui::scale_to_window` scales the whole of it with the window, so a size is
written once, in px, and never as a share of the window. What is always on
screen has nothing laid behind it,
and only what a player opens stands on a slab. Its type is
`plugins::lettering`'s: text that names no font is set in the words' face, a
name or a title is a `heading`, a number read at a glance a `number`, and only
text with a sign of the glyph font in it is `signs`. A font's file is named
nowhere else. Its letters differ in width, so what is to line up has a column
of its own and is never padded with spaces, and how much of a line fits is the
layout's to say and never a count. Words with the world or a picture behind them
are `Inked`, in place of a shadow.

**Stone.** What is cut of stone, a cap, a slab, a slot's frame, a bar, is a node
with a `plugins::stone::Stone`, drawn by one shader that holds its cuts, its
light and its tones (`shaders/stone.wesl`): a border or a rounded corner of a
node's own is another look beside it. What a slot says of what is in it is its
frame's `Edge`, and what its key does nothing for is `action_bar::GREYED`, a
skill and a mount alike. A sign of the HUD is a `plugins::signs::Sign`, its
shapes given there, and takes its colour from its picture's.

**Panels.** What opens over the world is a `stone::slab` in the one row they all
stand in, `character_panel::Panels`, with no place of its own: two open stand
side by side, and one placed by itself covers another. The menu, the settings and
the credits are no such panel: each has every key while it is open, and stands in
the middle of the window (`stone::slab_amid`). What is chosen of a list
stands on a dark plate (`stone::row`, `stone::on`). A thing held, worn or lying
is a `systems::cell`, wherever it is shown, and says nothing of what it gives:
that is said in one pane, `systems::inspect`, which every list opens by a digit
and leaves by 0, and in which Enter does the one thing that list is for. What else
may be done with the thing there is an `inspect::Offer`, a key and the stacks it
takes or gives. A new
icon costs nothing: a piece's is its model's blank, toned as it is painted
(`plugins::icon`), on the ground its suffix gives it.

**Aim.** G and T act on one thing: the nearest in reach of everything
either key acts on (`client::systems::aim`), cover or settler, drawn
outlined (`cover::outline`), the cap of the key that acts over it
(`aim::offer`). The key that is not
the thing's does nothing. A key that finds a target of its own acts on
something the player was not shown.

**Joining.** The server takes no client without a connect token sealed
with its key (`server::transport`). It makes one for each player the login
service passes on (`ServerNet::let_in`), and only an `admin` client makes its
own, with the key the server leaves on its machine as it opens
(`login::kept`). The game socket is the one socket for all of it, on either
side: a router gives each socket a place of its own, so where it is seen from
is asked from it, and the server sends from it to a client about to come. A
second socket for any of that opens the router to the wrong one. The function
passes messages and decides nothing; what is decided is the server's.
Anything may come to the socket now, from anyone: nothing read from it may
stop the server. Every ask is paid for, whoever makes it, so the function has
a door (`login::door`): shut, Google refuses an ask before the function runs
and charges nothing. JOINING on the admin console's Control page works it,
apart from the server, which starts and stops with the door as it stands. And
a client stops asking by itself: after ten minutes of failures, or at once
where it is out of date (`network::Link::Waiting`). A path that asks without
end is paid for without end.

**Two consoles.** The dev console is the menu a client draws over the
game in admin builds (`client::plugins::console`, `DevConsole`): it acts
on that client and on the world through `Try`, which the server takes
only from an admin's account (`renet::may_ask`), whatever the client was
built with. The admin console is the
program `crates/console` (`cargo run --bin console`): metrics, the
server's settings, the server itself, and whether players may join it.
Neither is called the other's name.

**Metrics.** A metric is made one way: declared in its process's module
of `common::metrics` (`client`, `server`) as a `Metric`, or a `Family`
where its labels are only known as the program runs, and recorded
through the process's `Metrics` resource, `record`, `record_in` or
`time`. A declaration says what producing the number needs, its topic,
its name and how what is recorded between two publications becomes the
one published, and whether it is time the metrics themselves take
(`overhead`), which the console sums into what measuring costs. How it
reads is its panel's: a console page is panels laid by hand in fixed
segments (`console::panel`), each a few rows on the page's summary and
everything of its subject when opened, and a panel names a number by its
declaration, never by a field's name. A number published or laid by a
string of its own is on no panel and in no cost.

**The server is the admin console's child.** Nothing else starts one:
`server::main` does not run without `common::settings::CONSOLE_ENV`,
which the console sets (`console::child`). The console holds the other
end of the server's standard input and lets go of it to stop it, so a
server whose console is gone writes what it holds and stops. A restart
is that and a new process, built anew where the console was run by
cargo. The server's environment and its output are the console's.

**Network events.** `Try` (client→server) → server validates → `Do`
(server→client broadcast). Never write `Do` directly.

**Async mesh pipeline.** All mesh generation runs off the main thread via
`AsyncComputeTaskPool`. The old entity stays visible until its task completes.
It reads the `Map` as chunks come into it, and a region built is final: so a
chunk is laid by `Map::lay` alone, each column with all it holds before the
levels it is found by. Ground put in before its hollows, its water or its bends
is meshed solid, dry or straight for good.

**Columns.** A tile is a point, `(q, r, z)`, and a column `(q, r)` may
hold several, one under another: the ground open to the sky, and under
it the floors of what is hollow, each carrying where the rock over it
begins (`Map::roof_over`), a level never nearer than
`common::grid::HEADROOM` and the height it runs through. That rock is
drawn from beneath, and stops the camera, through the height and the
corner rule as ground is (`movement::roof_y_under`), and a roof's front
ends on it. The rock is what lies between, so its faces
are worked out from the tiles and nothing else is kept of it; the
lowest tile of a column has rock under it without end and is drawn as
a surface alone. Which of a column's tiles a thing at a height has to
do with is one rule, `common::grid::stood`: the one it stands on, steps
to or drops to, or the one whose rock is a wall to it. Movement, the
paths, the mesh and the camera all read it (`Map::stood`). A read of
"the tile at (q, r)" (`Map::get_by_qr`, `ground_at`) is the open
ground, and is right only for what is asked of the sky's side: a
summary, a teleport, where rain falls. Whatever stands or moves at a
height asks by its height, or a walker under a roof is put on it. What
stands or lies on a tile is that tile's (`Map::cover_on`), kept and
sent by `(q, r, z)`: a pile laid under a roof lies on the floor there.
What is built, a hub, a den, a construct, stands on open ground alone and is
named by its column. So does what the world grows but dripstone, which is the
cover of a hall's floor (`Island::cover_under`): whatever asks what the world
made of a tile asks it of floors too, or lays bare ground over that.

A bridge's deck is a tile of its column and no rock (`Map::deck`). What asks by a height meets it
(`Map::stood`, `Map::column`, `Map::steps`), and what asks for the ground does not: `Map::open`,
`get_by_qr`, `ground_at` and `under_at` are the ground under it, so it shades nothing, is meshed
as nothing and is built on by no one. Not open is therefore not under rock: that is
`Map::under_rock`. Ground a headroom or less under a deck is what the deck stands on, and is in no
answer to a height.

**Outlines.** Where a tile's corners stand is its `Bends`, found by the
solver (`Island::bend`), sent with its chunk and kept with its column, one
plan for every tile of it (`Map::outline`, `common_bevy::outline`). A
corner a cliff goes by is slid toward the cliff's line, and only along the
line out of the tile the cliff parts from the other two
(`common::corner::parted`), so a side between two a walk apart stays
midway between them and a slope keeps its heights. The mesh, the physics,
the camera, the water and the outlines drawn on the ground all read it. A
bent tile may turn in at a corner, so nothing about it is asked of its
sides as lines without end. Levels, steps, reach and plans are the grid's
and know nothing of it. A face is lit by `surface::banded`, by what is
rock and what is air at each height of it, and parted where that changes:
lit by its own tile's side alone, each stands out from the next.

**The world.** The world is islands gathered in continents (**Continents**),
each solved from a cloud of points drawn from the world's seed and its
cell's hash (`world::island`): a point is a place, a height, a width, a
kind and how far a wood spreads from it. The solver resolves a cloud into
ground, ways and what stands on it, knowing only the cloud, and the same
cloud solves to the same island. A
feature of the world is a kind of point, a crag, a crossing, or what the solver makes
of one, a river of a spring, a wood of a wooded point (`Island::wooded`),
never a layer over the solved ground, and no climate decides it. What a cloud is drawn from but its biome
(**Biomes**) is
its island's outline and its character (`world::compose`): a trait gone all the way to an
end and one against it, from lots that no two cells beside each other draw one of. A character is odds, never a place or
a rule of the solver's, and the shape of the ground alone: what grows, how wet it is,
the rock and the ground's colour go by none of it, nor by height, so a biome
multiplies with it and does not repeat it. A point says where it lies, how high and how
wide, and the solver what it is, by one rule for all (`island::Claims`). Those that ask for
some of the same ground near one height are made one, from the lowest up: it keeps its place
and height and has as much ground as all of them asked for (`Island::left` are the rest). A
crossing keeps its own instead, since the other side of its bridge stands at that. Of
those that are left one whose middle is under a higher one's ground is a cavern, and the
ground over it goes on to past its walls; any other has all it asks for but what a higher one
lies over. So the ground is laid whole, then the caverns are hollowed in it, and the ways
go over and through it.

**Continents.** The cells are parted into regions of nineteen, and the islands of one are a
continent (`world::continent`): some of its cells hold an island, each beside another that does,
and the rest are open sea. An island's outline is finished before its cloud is drawn. It is grown
of a few areas, each with a height of its own (`compose::Plan`), and no shape is named and no rule
says where one is high; then those of a region are pulled together toward its middle, and where
two meet each place goes to the one it lies further inside, a strait left between. So an island
does not lie over its cell. Whose ground a tile is is `World::cell_of`'s to say, by the finished
coasts; `cell_at` is the lattice's and says nothing of it, and taken for it, it names an island
that may lie a cell or more away, or none. No island leaves its region, its shallows with it, and that is
what `ISLAND_CELL` is as wide as it is for: larger islands, pulled in less or strayed further, need
wider cells, or two continents meet, and land past its region's edge is read as sea
(`continent::tests::no_island_can_leave_its_region`).
Which islands lie about a place, and whose a tile is, take a continent laid out
the first time either is asked of it, a second or more: the server's main thread
asks neither of land about a player until that player's clouds are drawn, which is done
off it (`clouds::Sent::drawn`), or everyone stands still as one of them comes to
new land.

**Crossings.** Where the coasts of two islands of a continent come near each other each has a
landing for a bridge (`island::Kind::Crossing`, `compose::crossing`), at one height, which both work
out alike from the two outlines alone. It is a landing like any other: nothing is turned, moved or joined first
for its sake, and a rule that favours it takes away what comes of it meeting the rest, a cavern
a bridge leads into, a wide landing on a cliff. Its middle lies on the edge of the coast as the
plan has it (`island::strayed`), and not as the shore is drawn, which the coast strays from.

**Bridges.** A bridge stands at a crossing and nowhere else (`world::bridge`): a level straight
strip `WIDE` tiles across from the one landing's middle to the other's, laid in spans. The world
says of each column whether a deck may lie over it and which span it is of (`World::deck`), laid
or not, and slides the corners along the strip's edges either way (`World::bends`), so a region of
ground built before its bridge is final all the same. What players built is a bit to a tower and to a span, by the
two islands' cells, kept whole and beside the covers they changed (`WorldChanges::built`): a
second record of a bridge's tiles parts from the world they stand in. A deck comes to a client with
its chunk, and one laid since behind it on the same stream (`Event::Decked`). What is next
from where a player stands is `common_bevy::bridge::Bridge::next`'s to say, which the server builds by
and the client offers by: a tower at each end, each from its own shore, and once both stand, when
the cables hang, the spans from either end. The whole bridge is told besides as a place is
(`Place::Bridge`), of every
crossing near a player, begun or not, and of one begun as far as the ground is seen: that is what
is drawn (`client::systems::bridges`), one model by its number of spans, `bridge-<n>.glb`,
stretched to its length, its parts shown by their nodes' names, `tower-<end>`, `cable` and
`span-<k>`, as
far as they are built. Nothing is built on a deck and no one takes a piece down: a crossing may be an
island's only way off, and a blockade is its builder's alone to pull. On a map a deck is a `Stand`
of its own (`Stand::deck`), neither its column's open ground nor under rock, and a road.

**One pass.** The solve is planned and then built, once (`Island::solve`), and every landing is
come to by a way, which a wagon goes along: a bouncer is a shortcut, and nothing is
come to by a glide alone. What the plan weighs it may
weigh as long as it likes over points and ways, and it is final before a tile is
made: nothing is built to see whether it holds, tried and taken back, or solved again. What
nothing comes to (`Island::lost`) is a fault of the plan, which did not know something it
could have, and that is found and mended there, never by a rule for the landings that failed.

**Ways.** All the points are joined, those on open ground and those in the rock, by one search for
every way (`island::ways`). A way is its own ground: every tile across it is a floor at its height, in the
open and in the rock alike (`Island::lies`), so what is planned is what is walked. A plan that has
a way depend on how the land about it comes to stand is told how that is made twice, and the two part: at a
ledge, a brow, a landing's rim. The search has three rules, for each leg alike, the first and the last too:
no steeper than a wagon climbs where it lies on the island, since the plan is drawn out by a third in places;
in one place with another thing only level with it or a headroom and rock apart (`Net::lies`), a landing's
middle and the way itself being such things; and all its width on the island. What is not allowed for by those is
mended in them, never beside them. The land is made of a way
only where nothing else has the place, so a tunnel is only ever under a landing or another way and
nothing laid later unroofs it. Each lot of landings that are joined looks for the nearest it is not joined to, the fewest first and
of those the highest, and joins any way it meets. Once all are one, each landing has a further way
where one is easy and saves enough of the way round, and one at the most, or a search that
counts a thing apart that a walker finds joined goes on for ever.

**The ground.** The land is made of the ways and the points: a place takes
its height from the stretch of them that lies nearest (`island::Run`), a point's own as far
as that is wide (`Run::wide`), so it lies
level to a way, and ground nothing joins is never made: a run nothing walks
is a pit. A way's
slopes, its terraces and the ledges melted along it are read off the plateaus by a
place (`island::off_walked`), in the plan the outlines stray in (`island::strayed`):
the ways are looked for in that plan, and what is read where it lies, a floor, a flat, a
chamber, is not. None goes to the sea, and on some islands nothing
leads up from it.
The outline of the shore ends the land and owns none of it: whatever lies by
it runs on to it and stands down a face there to the sea (`Coast::foot`), so one climbs out of
the sea only where low ground comes to it. The plan is drawn
with lines and a tile is one height, so what is drawn thinner than a tile comes to
a tile here and none beside it, a hole or a piece of rock in the air: the tiles are
grown, each from one beside it (`Island::grow`), and whatever asks what stands at a
tile asks `dry` or `at` and never `drawn`, which knows nothing of the tile beside.
A drawn
point is never moved or changed; how many are drawn, how their heights
spread and where they are likelier are the composer's. What comes and goes, a den or a hub, is in no
cloud (**Places**). `design/islands.md` in the internal repo is the spec.

**Biomes.** What an island is but for its shape is its `common::Biome`, one to an
island whole, carried by its cloud (`Cloud::biome`): its rock, what grows on it
(`world::biome::growth`), its colours and how tall it stands. That last is one
number every height of its cloud is taken by as it is drawn (`biome::raise`), so the
solver knows nothing of it. `world::biome` draws it for a region of
seven cells, which is no continent's, from lots parted so that no two regions beside each other
are alike, and it knows nothing of the character nor the character of it. The colours are the
shaders' alone (`shaders/biome.wesl`), the same down to the water with no beach, found by the biome's place in `Biome::ALL`:
the ground's mesh carries that in its `uv.x`, near and far alike, and each thing of
the cover what `Kind::tint` makes of it, in its instance. So whatever is drawn on
an island asks the island's cloud for its biome, a place at a time where a region of
tiles has land of two (`world::collect_and_build_summary_mesh`), and a region waits
to be built until those clouds have come. The sea's floor is one sand under every
biome, since the triangles in the middle of a strait run from one number to
another. A biome is what a place is made of and a season what is happening to it, so
neither is told by a rule of the other's. What is in the air over an island is its
biome's and how that moves the season's (`plugins::weather::air`), drawn as the rain
is, in a box round the view: what
keeps to the ground is laid on the tiles' heights the shade reads
(`horizon::open_ground`), and what is lower than those is under rock and not
drawn, rain among it. A mote's place is worked out from the calendar's moment and its
speed, so a speed is never eased: the air dies down and gets up again as another. Snow
is no biome: it falls and lies over one line (`common_bevy::weather::snow_line`), the
year's and none on a dry biome, which every lit material reads from the horizon's
texture (`horizon::over_snow_line`). A new biome is a place at the end of `ALL`, a lot,
a growth, a height, a snow line or none,
an air, a hue on the maps (`client::systems::chart`) and a row of each table in the shader. A biome is
under no duty to hold what is built with.

**Caverns.** Nothing draws a cavern: a point whose middle is under a higher one's ground
is a chamber (`island::Chamber`), a landing with a wall and a roof, and
those that meet are a hall. Its roof is the land over it less three levels of rock, and no
higher than the chamber is wide enough for. It is no point of the open ground, or it would own
what lies nearest it and open the chamber to the sky, and nothing else is hollow: rock under a
point's ground goes all the way down. A chamber is come to as any landing is (**Ways**): a tunnel is
a way where it runs under a landing or another way, and may be cut into
the ground of the landings at its ends and no one else's. Chambers that meet
are one `island::Hall`, with one wall (`Hall::lid`): a wall or a
roof worked out for a chamber alone leaves needles where two cross. And no rock
by a hall's air is thinner than three tiles about a corner (`Island::dry`): what
the land's edge cuts thinner is no roof and no wall, or it hangs as posts a tile
wide and stands as bars in the mouths. So a column is drawn with the
ring beside it, and never read by `lies`, which has that rock in it. Its floor is
a `Stretch` of ground as the open ground is, by the same flats, plateaus and
ledges, about its landings and the ways in it as that is about its own: a rule for how ground stands is
written over a `Stretch`, or it holds in one and not the other. Every floor in
the rock, a tunnel's or a hall's, is `bored`, which is where water ends. A stalactite
is its floor's cover as a stalagmite is, in no one's way, and drawn from the
roof down (`cover::Stood::hung`) with its model turned over, and it and a pillar
stand only where rock goes on beside the root; a pillar is as tall
and as thick as the air it stands in says, so whatever asks its size asks the
map for its roof (`Footprint::of`). Dens, herds and hubs know nothing of caverns
yet: they are named by their column and stand on the open ground, so one put at
a room stands on the land over it.

**Bouncers.** A bouncer is a tile's cover (`Content::Bouncer`) that says how
many levels up it throws, and `common::throw` is the one arc the world lays
it by and the physics flies: a fall from before its top (`movement::thrown`).
Only a player is thrown (`MovementInput::collides`), a walk ends the sub-step
where it comes onto one, and on the way up nothing is landed on. One that holds
no way drifts to its middle as it goes up and comes down (`Walker::drawn`), so it
is thrown again until it moves. No one rides
on the way up: the physics has a rider afoot from the moment it is thrown
(`MovementInput::afoot`), and the server and the replay each take it off its
horse as that piece ends, by its air (`Air::thrown`), which lasts longer than
a piece may. One thrown
asks each column at the height it goes up to (`Walker::topping`), so a roof it
would be thrown into is a wall from the first: the physics has no ceiling, and
whatever else rises further than a jump needs the same. Where they stand is
the solve's (`Island::bouncers`), the same on both sides as the ground is. So what they are laid by is in
the cloud (`Cloud::bounds`), which the server draws by `Setting::BouncerWalk`
and `Setting::BouncerHeight`, and the client reads those settings nowhere. The
foot of a wall must be ground that is come to, and nothing is asked of its top. How
far a walk is, is told from the land a few tiles apart (`island::Walks`) and
never from the tiles: an island's take longer to read than all the rest of it
to solve, and only those by a throw are read, and a hall's, which are few. The
floor of each hall is a ground of its own there beside the open one, joined to it
by the tunnels and where the hall is open at a side, so one rule lays them all.
What stands on which floor is told by the level as well as the tile
(`Bouncer::level`, `Island::bare`), or one in a hall stands on the hill over it
too. Nothing grows on the way one throws, and in a hall nothing hangs over it.

**NNTree.** `common-bevy/plugins/nntree.rs` wraps `RTree<NearestNeighbor>` keyed
on `Loc`. Membership is automatic — `on_add`/`on_remove` hooks plus re-insert on
`Changed<Loc>`. Metric is Hexhattan: `max(|Δq|, |Δr|, |Δs|) + |Δz|` where
`s = -q - r`, and `distance_2` returns it squared. A query goes through
`NNTree::within_tiles`, which takes its radius in tiles and squares it: the
tree's own `locate_within_distance` takes it squared, and handed 100
searches radius 10. The tree passes over what lies too far by the straight
line between axial coordinates, up to √2 times the hex distance, so
`within_tiles` searches that much wider and measures what it finds: any
other query of the tree misses along one axis of the grid. One longer than a
tile has an entry on each it lies on: `within_tiles` gives it once, at the
nearest, and `tiles_within` every one.

**What the cover draws.** A region's trees are drawn a patch at a time
(`cover::draw::Patch`), each with a box of its own, since a far island is
a few regions of many thousand trees and a corner of it in sight would draw
them all. A patch is dropped where it is out of the frustum or under the
sea's horizon (`cover::cull::Sight`), and on the GPU where its box was
behind what the last frame drew (`cull::cull`, `cull::read_depth`). It is
the last frame's depth because this frame's costs more than it saves: a
depth pass of the cover's own and the whole depth copied over again. So a
box is looked for a square past its edges, and what every view last drew
is let go when the render origin moves (`follow_origin`). The depth
prepass and the opaque pass draw from one list (`StandDraws`), and so drop
the same patches. `Placed::reach` is how far a thing stands from its foot:
a shader that draws it past that, or anywhere but where
`curve::lowered_at` puts its box, makes trees wink out at a hill's edge.
The dev console's Client menu steps the culling back (`Culling`), so what
each step is worth is measured in one scene; a frame's cost swings with
where the camera looks and is never compared across runs.

**Gel.** A material its asset gives an alpha is gel, a slime's body
(`plugins::cel`, `Cel::gel`): blended, sorted over the water, thicker to
look through at its edge, and written to the frame's depth as it is drawn,
once everything in it and behind it is there. The ink lines it from that
depth (`shaders/ink.wesl`) and leaves what shows through a fainter line. In
the prepass it would hide what is behind it, so a pass that reads the
prepass knows nothing of it. A solid body drawn see-through for a while, a
lurker (`systems::ghost`), is no gel and gets no edge.

**Clips.** An actor's GLB names its animations — `_tee`, `idle`, `walk`,
`jog`, `run`, `back`, `sidle` and `shuffle`, a step to its left and the quick
one, `swim`, `tread`, `jump`, the jumps taken at a run,
`hurdle` on four legs and `hurdle_left` and `hurdle_right` off a person's
one foot or the other, `attack` and `heavy`, the simple blow and the heavy
one, which every body that fights has, `counter`, `chop`, `mine`, `pickup`,
`work`, hands busy at what is being raised, `sleep`,
`graze`, an animal standing at its ease, `mounted`, the rider sitting
its horse, `glide`, hung from its glider's
bar, `ski`, `ski_push`, `ski_plough` and `ski_air`, on its skis, each of which
follows its foot (`mount::lean`), so a clip turns a ski by turning a foot, `death`, from its stance to where it lies, and
the ones a skill plays of its own, `frenzy`, `slam`, `parry` and `disengage`
for a Leap, whichever way it goes, and for a blow that springs its user clear — and
`client::systems::animator::Clips` finds each by name from
`Gltf::named_animations` when the scene is ready, so a new clip is a new
name and an actor lacking one has no node for it: a Frenzy or a heavy blow it
lacks plays its `attack` (`Clip::stand_in`). A clip that lands a blow declares
its `strike`, the moment it meets what it hits, and is wound up
against the activation so the strike falls as it ends; a clip declaring
none plays as authored. A player's swing is one clip to a class of weapon,
`swing_sword`, `swing_axe`, `swing_mace`, or `swing_fist` for a bare hand, which declares
its `blows`, the `strike` of each and the `freeze` it is held at behind it. It
holds at a freeze for as long as the next blow may
follow (`Tuning::chain_secs`) and then gives way. All a body does, a swing or a
one-shot, `client::systems::swing` lays over whatever it is at, which goes on
under it: of a body that swings, from `spine1` up by masks in the graph, and the
legs with it only where it stands or is carried by what it does; of any other,
whole, and it lets go of a blow that has landed to go on. Nothing but that plays
one, or a gait under it stops. Its pose is worked out from
the clock each frame and never played, so it is the same on every client; what
is added to it that is kept from frame to frame parts them. The actor holds its `Gltf` root (`animator::Rig`) from spawn or the names are gone by then. A
jump clip never rises: the armature node's `animgen` extras declare
`leave`, `freeze` and `land` in seconds, and `animator::Jumping` plays its
push through the crouch, so the leave falls as the body rises, then on to
the freeze, holds it there by speed (never
`pause`, which `AnimationTransitions::play` will not fade out), resumes it
when the fall at `GRAVITY` has `land − freeze` left, and plays it out from
`land` once the ground comes, where the actor stands: a landing keeps its
feet where they came down, so one that travels on is in its gait at once.
Any clip may declare a `freeze`, the moment it is held at: the jump adds
`leave` and `land` to its own, and the pickup plays to its freeze and
holds there while the loot window is open. A gait, the walk, the jog or
the run, declares its `stride` and `seconds` there too;
`Clips::gait` plays the one whose rate keeps the feet planted at the drawn
speed nearest its authored pace. A lofted gait also declares its
`flights`, each moment no foot is down; faster than its pace it keeps its
footfall (`Stride::lope`): a contact plays at the rate, and every
flight slower by the time that saves, so a cycle lasts as authored while
the physics carries the actor on through the air. A gait with no flight spins its
feet to match the ground. Moving back against its facing, an actor plays
its `back` gait forward where it has one, else its gait ahead reversed.
Squarely to a side it steps with its chest ahead, `sidle` or `shuffle` by its
pace, played backward to its right, and on any course between that and ahead or
back its body is turned under it until its gait goes that way (`Clips::leans`),
as a body with no such step is to the side itself. On its own two feet its chest
is turned back by as much (`client::systems::waist`), so what it does goes by its
heading whatever its legs are at.

**The fallen.** One that dies is gone from the server at once, a player
kept waiting for its respawn, and what is left of it is the client's: a
body with `DeathMarker`, in the world to be seen and in nothing else
(`client::systems::fallen`). It is targeted by no one, and lets go of all it
was doing, which the server does too (`Air::let_go`, `Status::ended`). It
is still in the physics and still placed by `actor::update`, so one struck
down in the air comes down, and `animator` plays its `death` and holds the
end, whatever else is told of it. It sinks and is gone but for the client's
own. What has no `death` is gone at once. A dead player's keys are none, on
the server and in the client's replay alike, and its body goes on through
the same inputs: a side that skips them leaves it in the air for the other
to correct.

**Sizes.** A body kin of another is the size of that one in its file, on its
joints and in its clips, so what is cut for the one fits the other. How
much larger it is drawn is the scale of its file's root, and what it wears
hangs from its joints and grows with it. So a length read off a body's file, of
its mesh, its joints or what its clips declare, is read times that scale:
`common/build.rs` does it for what the game measures (`common::body`),
`Clips::declare` for the strides and `spine::find` for where the joints
rest. One read without it is another body's.

**Worn pieces.** Which pieces and sets exist is the assets' to say:
`common::kit::PIECES` and `SETS`, baked from `models/kit.json`, and
`Piece` is a place in that table, never an enum the code keeps. An item
is a piece, what it gives (**Gear**) and a seed, a byte: the cut in the high two
bits, the colouring in the low three, each wrapping at what the piece and
its set have, so every cut comes in every colouring. The three between are
for the skin a cut wears, of which there is one yet, and are nought in every
seed made. What a cut but the common one is called is its set's to say
(`kit::Set::cuts`), and stands before a piece's name (`Item::prefix`). A seed is made by `equipment::make` alone and read
through `Item::shape` and `Item::colouring` and nowhere else. The first cut of
a piece is its common one. The piece
loads from `models/<piece>-<cut>.glb`, scene = its cut, `<cut>` the body
it is cut for, the actor's own or the one its people is kin of
(`actor::cut_name`), as a child of the actor, and is painted in its
colouring: each
mesh's material, by the name its glTF gives it, takes what the set's
colouring makes of the name (`plugins::cel::Dye`). Its icon ships as a
blank to a cut, light and material and no colour, and `plugins::icon`
paints it in each colouring as it loads. `client::systems::equipment` points its
skin's joints at the actor's by name, or hangs a socket piece from the rig's
`socket.<name>` node, and drops the GLB's copy of the rig.
`client::systems::hiding` reads the node extras: `covers`, triangles of the
mesh of the body it is cut for that the piece's leather lies over, listed
by the name of the material they are of, each numbered in that material's
own primitive, and `kin`, the same of each kin's own mesh; `socket`. It draws the actor from cached copies without them, shared by
every actor in the same combination, each holding the vertices it draws
and no other, since a body's morph targets say something of every one; no
piece hides any of another. `Piece::name` is the asset
stem, and code that needs one piece asks for it by that name
(`Piece::named`). A piece is drawn only on a body the assets cut it for
(`Piece::fits`). A set of kind `Base` is what a body shows where
nothing is worn: its pieces are drawn in the slots left empty
(`Equipment::shown`) and are never an item, worn, bagged or kept, no
more than the sets of kind `Hair`, `Beard`, `Tail` and `Marking` are
(`Kind::is_item`).

**Gear.** An item has a level and gives some stats or none (`gear::Gives`), which
go together only as a `gear::Suffix` has them, so many of its stats in its order,
and how many is how good it is: two pieces of a level give as much of a stat as each
other, to whoever wears them, so nothing else of a find varies. What is worn
moves an absolute, a contest or one of the three no build gives, and never a
share (`ActorAttributes::share`), so it reaches no rung of a commitment. A stat
worth little to every build is mended in its attribute, never on the piece. What
a player's gear gives it is in its `ActorAttributes`, worked out by the server
as what it wears or its level changes (`equipment::gear_up`), told to the
clients and kept nowhere. So how long a blow or a skill of an actor's takes, and
its rest, are asked of its attributes (`activation`, `rests`) and not of
`Tuning`: both sides start a player's blows, and one that misses its Haste parts
from the other. Nothing goes on or off in a fight.

**Loot.** What a creature leaves is drawn as it dies (`loot::leave_loot`), and
nothing lists what is where: its level is the creature's, each stat it gives
**Salvage and upgrades.** What a piece comes apart into and what bettering one takes
are one rule (`common_bevy::upgrade`), which the server does them by and the client
offers them by: one of what the piece is made of (`kit::Kind::made_of`) to a slot it
fills, and components, which nothing else gives. Worn or not, a piece is bettered
only if it has a suffix, and never past its owner's level, or the level of the
country a player dares stops being what its finds go by. An item is a value, so a
bettered one is another: the ledger is told that the one went and the other came
(`Cause::Upgrade`), and the panel follows it from the one to the other. No way to
better a piece may give back in salvage all it took, or it is turned round without
end.

comes by one chance asked again, so most give none, its suffix is one the
attribute that creature builds leads, and its look is the land's (`loot::Fashion`): a style to a
continent, in the style's common cut, or now and then in the one its island has
for its own, and in any colouring. It is for one of the players who fought the creature (`landing::Fought`),
drawn evenly, and that one's alone for a while: a second way to share it, a
piece to each, has a crowd bring more into play. A pile of anything keeps since
when it has lain, by the calendar, and is gone in the end (`gathering::decay`).

**Levels.** What pays a player experience writes a `levels::Earned`, and
`levels::raise` alone gives it: it knows the last level, tells the player what it
earned and everyone who sees it that it rose, and the store keeps what `Experience`
changed. A death pays by `landing::Fought`, as loot is given. How hard the country
is, is `Hubs::wild`'s to say, and what stands in it goes by `dens::together` and
`dens::each_at`, a herd's and a pack's alike: a number of its own for how far below
the country some kind stands is stopped at level 1 by the haven, where a new player
then meets several of its own level at once. The lower bound on what pays
(`Setting::ExperienceBelow`) is at the least as far as the largest herd stands under
its country.

**Looks.** What a character may look like is the assets' to say:
`common::look::PEOPLES`, baked from `actors/looks.json`, a people to a
body. Peoples are kin: one rig, one set of clips and one cut of every
piece (`People::cut`), on skins of their own. Who an actor is carries its
people (`ActorIdentity::Player`, `Settler`), so `ActorIdentity::body` still
answers alone, for the physics' draft as for the drawing; the rest is
its `Look`, one of each thing its people may have by the thing's number
and its sliders in steps, and its voice (**Voices**). A look is laid on by name
(`client::systems::look`): each material under the actor whose name it
has a colour for is painted (`cel::Dye`), and each `MorphWeights` node
under it, the body's and every piece's, stands each target where
`Look::weight` says, the sum of what the people and each thing of its look
stand it: a kin is a target of every piece, and a face moves a piece by
the girth of the head it is on and has no target there. So a body, a piece, a face or a slider the assets
add needs nothing here, and a target moves skin and never a joint. Hair, a
beard, a tail and a marking are pieces of the kit the look wears, a
catkin's ears and an owlkin's tufts being its hair, drawn by
`Equipment::shown` as what is worn is, the last two whatever is worn. A
marking lies on the very skin, so it is cut for the actor's own body and
not for the one its people wears the cuts of. A `Look` a client sent is anything
until `Look::fitted`, which the server applies as it reads one; it is set
only on a character out of the world (`Characters::set_look`), through
`Event::SetLook`, and answered with `Event::Wearing`. The creator
(`shell::creator`) lists what the people has and names nothing of it.

**Names.** A character's name is a `CharacterName`, and nothing else is one:
what is none does not read off the wire. It is given once, with the first
look, and only the store can say whether it is free (`Store::call`, by
`CharacterName::alike`), so the server asks and answers a frame or more later
(`Characters::call`). An actor is written of by `target_frame::called`.

**Voices.** An NPC speaks by a `plugins::voices::Voiced::Say`: at whom it is
heard, or none for a screen, its look, a line of English, a mood. The line
is made in the tongue the look's people has (`voice::Tongue`) and the voice
the look has, its steps of each `look::Trait` between the ends of the
people's (`Voice::of`), off the main thread, and plays as its speaker's
child, so it goes where the speaker goes. A settler's is drawn with its look
and a player's chosen in the creator, and there is no other voice. The
English is shown nowhere, and what a player must know is on a panel in
signs. A people the assets add needs a tongue of its own in
`voice::tongue::TONGUES`. A word is drawn and never kept: a change to a
tongue's sounds, their weights or its `salt` changes every word it has.
What a hailed settler says is `systems::talk`'s. A cry in a fight is no
word (`Voiced::Cry`, `voice::cry`): each tongue has its own ways of each,
made of its sounds as they stand, and when one is let out is
`systems::cries`'s. So is when a heavy blow is heaved, which is no voice's but
one sound for all (`sfx::Play::heave`), asked for before the blow lands. Only
what has a look lets out either, so a beast is silent.

**Adjustments.** What an admin has changed of a player's character, its level or
where it stands, is asked for on the admin console as a row of the store's
`adjustment` table (`common::adjustment`), and made by the server alone, on the
character in its world (`systems::adjustments`): a server writes a character
whole from its own memory, so one changed in the store is changed back. So one
asked of a player who is out waits until that enters. The row goes in the write
that keeps the character as it was made, and each has a number of its own, which
a server makes once. What a character has come to, the console reads out of its
kept state by name (`persistence::character::State`). Who is in the world is
`account.playing`, true only while the server that holds the account is still
connected to the store under its `holder`'s name: one that died never took it
back.

**Kept by number.** The store keeps a piece, a suffix it has, a material, a skill, an
archetype, an animal, which is numbered with them, and a ledger entry's
cause by its `id()`, never by a name or a
place in a table: a piece's from the assets (`kit.IDS` in modelgen,
shipped in `kit.json`), `Suffix::id`, `Material::id`, `AbilityType::id`,
`EnemyArchetype::id`, `economy::Cause::id`, `Adjustment::id` and `settings::Setting::id` in code. A number is given once. A rename or a rework
keeps it, a new thing takes the next never used, and a removed thing's is
never given again, or every one a player holds becomes the other thing.
What a build has no number for stays in the store, carried beside its
character or pile (`persistence::stored`).

**Constructs.** What players build is a tile's cover like a tree or a
pile: `common::building` is the one rule for what a tile takes and what a
construct leaves when it comes down, which the server applies and the
client offers its choices by. A player builds a hearth or a blockade,
and raises a hub its hitching post and first tents; the rest of a hub
is its planners'. A construct stands in
the centre slot and holds the other six as `Filled`, so fullness and
every drop read the tile with no rule of their own. Whose it is, and
its hub, are the server's
(`building::Constructs`, `hubs::Hubs`), never the cover's. Which way a
thing built faces is the cover's (`Cover::facing`, one of
`cover::FACINGS`): a wall's stakes face out of their hub, set as the
settler drives them, and the client turns the model by it and asks no
hub.

**Ghosts.** What is drawn see-through is a `client::systems::ghost::Ghost`, a component on the
thing that every mesh under it is drawn by, and nothing else swaps a material for one: a lurker,
what is planned and what is being raised. What is being taken down is no ghost: it stands as it is,
a red line round it (`cover::outline::Line::Falls`), and so does what a plan gave up until its settlers
have it down, which is a camp's to say (`Camp::clearing`) and told with its hub (`Place::Hub`). Whatever a player raises or
takes down by hand is an `Activity::Raise`, `Raze` or `Placed` of its `common::building::Site`, which
the server says as it does any work, so its ghost is seen by all who see its
builder. Asking to build places a thing (`Hands::place`) and no more: `building::work_on_placed` sets
its builder to work on it, once that stands still beside it, and again after each time it stepped
away; `client::systems::raising` finds every one there is and keeps a work's until what is
drawn is as the work leaves it. A new thing built by hand is a `building::Raised`, or it is solid
before it stands.

**Nests.** The world knows nothing of dens: its landings are bare, for
whatever comes to live there. The server says where one stands, on any
tile, and for now puts a few on each island's narrowest landings
(`server::systems::dens::sited`), every one of an island known at once. In
the open nothing dens (`EnemyArchetype::denning_on`). A
nest stands on every site unless it is broken (`Dens::broken`): the country is
full where no one has been, and only what players changed is kept, a tile and
the moment it broke. Nothing breaks a nest or raises one but `Dens::died`,
`Dens::raise` and quiet ground (`Hubs::quiet`); a path that puts a den on a
site because a player is near refills what was cleared. One is due
`Setting::NestReturn` after it broke: raised where it lies on an island whose
herds no one holds, and on one they do hold only by the herd of its kind that
comes to it (**Herds**), or it would stand up before a player. A nest's
creatures are at `Hubs::level` where it stands, read as they are made and kept
nowhere, so a hub's push reaches the nests already there. A den's pack is
groups, each its own engagement at a post. A creature with nothing to fight
strolls round its post (`chase::STROLL`), its spot a draw on the clock
(`chase::spot`) and nothing kept, and takes a target from
`dens::NOTICE` of where it is, alone: nothing calls another creature to
its fight, of its group or the next.

**Climbs.** What a body steps onto from a tile is one rule,
`movement::Climb`: a walk for settlers and wagons, a player's jump for a
herd on its way, and for a wild creature in a chase or on its way home
from one a `BOUND`, three levels and over a blockade; and each as the body it
is of has it (`Climb::by`): over a gap a tile wide, however deep, as far as
its jump carries it, and for one that slinks as it slinks (**Slinking**). A
gap is ground that falls away from both sides further than a walk; a step over
one is two tiles or more, so what takes a step to be to a tile beside asks
`path::first_over`. A search
(`path::search`), a chart (`chart::Leaf::climbed`) and the jump itself
(`Body::jump`, where `Climb::rises` says) all read it: a way found by
one climb and walked by another ends at the foot of a ledge. A creature
jumps only from where the jump comes down on the tile it is for, which
is asked by flying it (`Body::comes_down_on`), never by a reach of its
own: a slow, a thicket or a bent ledge shortens the one and not the
other, and it hops at the foot. It crouches as its tick ends
(`chase::take_off`), at a run where that does not carry it past, so its
clients hear of the whole jump and draw it. A step so found is the physics' to
walk and nothing else's to judge (`Body::step_toward`, which settlers and
drivers walk by as creatures do). It goes at the middle of the tile it is for,
from wherever in its own the body is, and what its way goes past, a tile it
would fall into or, to one longer than a tile, any other, is shut to its feet
at any height (`Shut::keeping`): an edge carries it along as a wall does, on
foot, in a jump and as it hangs over one. A walker with a say of its own in
whether to take a step refuses one the search gave it, which gives it again,
the same, for good. Which tile beside it is nearer over open ground is one read
too (`chase::nearer`). A settler steps to the next corner of its way
(`path::corners`), many tiles off, and whether it walks straight there is
`path::straight`'s to say, by the bearings it has and from where it stands: by
the line between two middles it is held at a cliff it cannot follow. Where it
does not, it goes by the next tile of the way (`path::rejoin`), and never back
to its own middle to try again, which it comes near and never onto. A creature
steps to whichever tile is nearer where it strikes from wherever going straight
serves (`path::open`), and by a way where it does not
(`behaviour::trail::Trail`), found once and kept to while its goal stays. One
that finds none lets its target go, and takes no target it has none to, and one
that finds none to where it strolls goes home (`Status::returning`), the one
way back there is, whatever led it off. A foe in the air is come at by the
ground under it, or every hop would shake a creature off. A step that leaves
the ground is gone through with (`Trail::onto`), whatever its creature decides
meanwhile.

**Herds.** What dens nowhere wanders an island's landings
(`server::systems::herds`): the animals, and the wild dog, an archetype. An
animal is a kind (`animal::Animal`) that fights as an archetype does
(`ActorIdentity::fights_as`), so it needs no blow or build of its
own; whatever asks how a creature fights asks that, never for
`ActorIdentity::Npc`. A landing is one herd's from when that is called to it
(`Herd::landing`), and none's while a nest holds it (`Dens::holds`): that is
the whole of what keeps herds apart and the only bound on how many come, since
two are called for each killed. A second way for one to come that does not ask
`herds::free` fills the roads without end. None comes or goes where a player
could see it: it sets out from ground hidden from every player as it does
(`herds::unseen`), found by looking and never kept, and one that leaves is gone
only on such ground. What may be seen is judged from a camera's height over
each player, all round it, against the land alone, and looked for off the main
thread (`herds::search`), since a tile is asked of every player near. The herds of an island are held while
a player is near it and kept nowhere, so nothing outside may count on one. One
in sight is an engagement whose place walks (`Chase::roams`, set by
`engagement::roam`), and one no player is near walks the same way with nothing
of it in the world. The country, a chart by
`Climb::JUMP` with the sea and quiet ground shut, is read off the main
thread from the world's generator with what players changed laid over it,
since an island is wider than what a server holds about a player on its
shore.

**Places.** A den, a hub and a bridge (**Bridges**) are told to a client by one rule wherever
they are, `Event::Place`, whole and again as they change
(`server::systems::places`), out to the far ground's reach. The far ground
is drawn from the clouds, which know nothing of either, so
`client::systems::relief` stands them on their island (`settled`): a hub's
tiles as the server told them, a den's pieces, and round those the wood
the den leaves, by the rule the server clears it by
(`common_bevy::den::cleared_cover`). What grows or lies there stands as
its card, and what is small and by itself (`Kind::scattered`), a bush, a
boulder, a bouncer, is left out once it is under the far ground's own
tolerance, but never a tree, for a wood is seen by all of them; what faces a way, a den or anything built (`Kind::faces`), as
its model, flagged far (`Instance::far`) so it is drawn past the ring as
the tiles' is inside it.

**Hubs.** A hub is the ground it claims, its zones and what stands in
it: `common_bevy::plan` is the one rule for all three, and for the wall,
the tightest outline round the claim (`qrz::outline`). Its ground is
what is walked to from its hearth inside that outline and over none of
its stakes, and what that goes all the way round (`plan::Laid`), so
whoever is in it walks to every tile of its wall, and where it stops at
a cliff nothing wild gets over (`plan::Cliff::Sheer`, higher than
`movement::Climb::most`) no stakes stand. Only its cliffs say where it
stops, never a tree, which is felled: they are kept with it, or a server
that starts again draws its ground over them. It is planned for a number
of residents and claims ground out to the wall that number takes
(`plan::wall_for`), cliff counted with stakes (`plan::Hub::wall`); a
zone is a centre, a tile lying in the zone
whose centre is nearest; a building stands in its own zone, apart from
every other (`plan::SPACE`). `common_bevy::hubs::Hubs` holds every hub
by those rules. Nothing changes a hub but a plan: each asking method of
`Hubs` (`planned`, `raised`, `raised_at`, `upgraded`, `downgraded`,
`zoned`, `walling`, `shrunk`) says what one would do and `Hubs::carry` does it. Players coming and
going change who lives in its homes, and so the wall its residents
defend, never its ground. A zone is its planner's (`Hubs::hire`), and a
hub with no logistics planner has no stakes. A hearth is laid on the
tile faced, on no hub's ground, and a hub taken in keeps none of its
own. A second rule for where a thing of a hub stands, a lattice or a
yard, puts it off the one the planners place by. The rules plan round
the ground: nothing on a tile the hub was told is barred, a tree, a
boulder, water, nothing on both of two tiles with a cliff between
(`plan::Hub::grounded`), and nothing nearer a cliff its ground stops at
than a wall is to what it is drawn round (`plan::Laid::clear`). What the
ground bars is the world's to say, and the server says it before a hearth
is laid (`Hubs::told`) and again before anything is planned
(`settlers::survey`, `Hubs::survey`), its levels from the world where the
map holds none; a path that plans without it plans a home through a tree
and a wall over a cliff.

**Buildings on more tiles than one.** A home is upgraded through
`building::Fixture::{Pavilion, House, Tenement}`, each on the
footprint its model is built on (`Fixture::tiles`, the planner's
`plan::shape` and modelgen's `homes.TILES`, which must stay the same
three lists). It stands on the first of its tiles, turned in sixths
by the way its cover faces (`building::turn`), and its other tiles
hold `Content::Annex`, each facing the next tile toward the one that
holds it: `building::holder` finds the building from any tile by
steps, never a search. A claim is of the building the tile named is
held by, which the server resolves through `holder`; an upgrade or a
downgrade is of the plan's, whose item stands on any of its tiles
(`Hubs::item_on`).

**Paths and doors.** A hub's paths are a tree from its hearth, kept
with the hub as each tile and the next toward the hearth
(`plan::Hub::paths`): one to the way in, one to every building's front.
Where a building is entered is its model's to say: each seed's first
node declares `door`, the tile it opens on, `common` bakes them
(`building::DOORS`), and which seed stands on a tile is the tile's
(`building::variation`), so the planner, the server that turns the
cover and the client that draws the seed agree with nothing kept. A
front is fixed where a building is placed (`plan::Seat`), and only
`Hub::pathed` lays or leaves a path: it keeps what leads to the hearth
and joins what was cut off. Every fixture but the stakes is drawn
turned by its cover (`building::turn`), so it opens where the plan has
its front. A door chosen anywhere else, or a path laid by another
rule, leaves a building facing ground no path comes to.

**Planning.** P on a hub's ground opens the hub from above
(`client::systems::planning`): the server sends it whole
(`Event::Layout`, `settlers::laid_out`), a cursor moves over it, each
planner has a tab of its actions, and what the server
says the action would change (`Event::Planned`) is drawn over the hub
before Enter has it done. Orders are taken from anywhere on the hub's
ground, by the planner whose they are; one at work says what an order
would do and does none. The panel draws and asks; every plan is the
server's.

**Settlers.** A hub is raised by its players and its planners, never
the world and never by a rule of its own. A player raises its hitching
post and its first tents by hand (`server::systems::building`,
`Job::Raise`), and no settler comes before the post stands.
`server::systems::settlers` holds a camp for every hub, and makes the
ground what the hub's plans say (`settlers::next_step`): what a plan
gave up taken down, each thing a planner was asked for raised, then
stakes along the wall, of what players handed over and what was taken
down, which is built with again (`Camp::credit`). A step is its zone's
planner's (`Step::zone`) and waits while that zone has none; each
planner has one thing begun at a time (`Camp::rising`), all of them at
once, and takes only its own zone's orders. Every settler a hub houses
has a body: a planner with nothing to do stands on its own side of its
zone's centre (`settlers::side`), any other walks the hub. Where a
player returns (`Home`, a hearth) and where it lives (`Lives`, a home
of a hub) are two things, and the client asks twice before either is
changed for another. What is
raised for a hub is the hub's (`building::Owner::Camp`) and no player's
to take down. A settler is in the world only by day and near a
player; `settlers::catch_up` gives a camp found again the work of the
daytime between, each planner the whole of it but what its wagon was on
the road, through the same `begin` and `advance` the walked work goes by,
so the two never differ. A thing being raised is its tile's
cover (`Content::Raising`, a stage of `building::STAGES`), each stage a
model of its own, `models/<stem>-raising-<stage>.glb`. It finds its way
by `common_bevy::path`, A* over what `Map::neighbors` and fullness let a
walker step on.

**Maps.** A map is a piece of the kit's map kind and one of a kind:
`Item::instance` is its number, and `server::systems::charts::Charts`
holds what each number charted, a `common_bevy::chart::Leaf` to a chunk.
A map is a snapshot: only being carried past a chunk again changes what
it holds of it, the hearths that stood there with the ground. A leaf holds
tiles and not columns, each by its level, so ways over and under each other
are parts of their own and nothing about them is a special case; a tile of a
way, a `Leg`'s, is a `Qrz`, or a wagon whose tunnel is shut is taken for one
on the hill over it. From the open a map charts the open ground alone, and
under rock the floors a few steps' walk from its holder (`charts::WALKED`),
counted along the floor and never through the rock: a tunnel is walked to be
charted, and a hall under another is not seen from it. What a
client is sent of a map is a page to a chunk (`common_bevy::picture`):
a few samples of its ground and of the floors under it, its biome, how its parts join the
chunks beside it and by which tile, and the hubs that stood in it. Never the leaves.
What a picture leaves out, a crag's boulders and the ground a brow juts over, is
left out by one flag of a tile (`Stand::drawn`) that no way asks: left out of the
leaf instead, a wagon is sent through the boulders. The land is drawn in its
biome's hue and as light as it is high, by one scale for every biome, so two shades
are compared across a strait (`client::systems::chart`). Each goes once to
whoever carries the map, with nothing asked, and again when the map
charts that chunk over (`charts::Carried`), so charting a chunk costs
that chunk. One search finds a way's chunks (`chart::route`), over
parts and how they join, and it is the search that is asked and never the
solver's ways (`Island::ways`), which know no hub, no blockade and nothing
players build. They are its cheap ground: where one runs from a chunk to the
next (`world::Tile::road`, `ways_under`) the crossing costs what smooth ground does
(`chart::toll`) and is made there, so wagons keep to roads. The server runs it on a chart as a wagon is
sent and fills in the steps inside each chunk, the client runs it on
its sketches to draw, and the two cross the same chunks. A second
search, or one that reads what a sketch does not carry, parts them. A
reader sees nothing of the world as it is now but where it stands. Beside the maps `Charts::lies` holds the ground as it
lies now, kept up as tiles change, and a way found on a map
(`Chart::way`, a `Leg` to a chunk, never a tile at a time) is tried
against it a leg at a time (`Chart::open`). Whatever travels by a map
goes that way: plan on the map, try on `lies`, and never plan on `lies`,
or a blockade stops no one. The end of a way is all that is found on
`lies` (`Trip::aim`): its last leg out, to the hub standing there now, and
what is left of it on the ground of the hub it is bound for, since what a
hub raises on its own ground is no blockade.

**Stores.** What a hub's storehouse holds is each player's own
(`haul::Depots`, a stack and its player, `haul::Owned`): what it left
there and what wagons brought of its loading, since a wagon's load
says whose each stack is from the bag to the storehouse. A player takes
its own and what is no one's, never another's
(`settlers::try_store`). A path that loads, hauls or stores a stack
without its player makes it anyone's.

**Logistics.** A camp's wagon is sent by a map to another hub
(`server::systems::haul`), and its `Trip` is the calendar's daytime
passing: `settlers::haul` carries every trip on each tick, seen or not,
and is the one authority on where a wagon is. The settler walking the
road is drawn from the trip and never moves it, so nothing it meets
changes when the wagon arrives; a blockade stops the trip itself,
through `Charts::lies`. A stopped wagon waits, however long, pinned on
the compass of those it matters to (`settlers::tell_stopped`), and goes
on when its leg opens or its driver is handed a map there: a new trip
from where it stands (`haul::destinations`), never a way found on `lies`
but on the ground of the hub it is bound for.

**Rollback.** Every table the store keeps of the world journals its
changes (`history`, by the `journal` trigger), each stamped with the
calendar moment its writer declared (`SET LOCAL mmo.when`), and
`Store::roll_back` undoes them back to a moment, on the calendar or the
real clock. Two gates hold it whole: the store does not open while a
table is neither journaled nor named in `store::UNJOURNALED`, and a
journaled table refuses a change that names no moment. A new kept table
takes the trigger in its migration; a migration that changes kept rows
sets `mmo.when` first. A rolled-back server writes nothing more and
stops, since its memory is of a world that is gone.

**Free materials.** `Setting::FreeMaterials` is for trying what is
built without the gathering: a build by hand is given exactly what it
lacks as it is asked for (`building::lacking`), a map drawn its fibre
(`charts::try_draw`), and a camp what its
hub's plans lack as it is hailed or given a plan (`settlers::grant`),
each announced as a `Moved` from the world. Nothing is kept in a bag
for it.

**Settings.** A number an admin may change without a build is a
`common::settings::Setting`, never a `const`, and a row of the store's
`setting` table. It is declared in one place, a row of the table in
`common::settings`, which says everything of it: its id, its unit, its
range, what it is as built, and its place on the admin console, under a
`Subject` and folded away there where it is `advanced`. The admin
console changes it in the store, server running or
not; the server never writes one. It reads them all as it starts, hears
each change from the store (`Store::hear`, told by the table's trigger)
and tells every client. A hot one is read from
`common_bevy::settings::Settings` each time it is used, on either side,
so a change holds within a frame of being heard; a cold one is read once
as the server starts. A setting is hot only where nothing built from it
is kept around, so a wait that may be long keeps the moment it began and
not the moment it ends. A reader that copies a hot one into its own state follows
`Settings` as it changes, as `settlers::heed_settings` does. The physics
is given them in its input (`MovementInput::settings`) and reads no
other, so the client's replay runs what the server did. The numbers of a
fight are none of these: they are `Tuning`'s, which the arena searches.
The table is not journaled: a rollback leaves the settings as they are.

**Economy.** An item appearing, being consumed or changing holder is
announced as a `server::systems::economy::Moved` the frame it happens,
from the world or to it where it enters or leaves play, and the store
appends each to its ledger in the write that carries the holders. A path
that gives, takes or moves an item without one unbalances the ledger.

**Water.** Water lies over a tile, never over a column: a lake runs on
under a brow and a river under a bridge, and the ground over them is
dry. A tile's water is one surface: the height it runs through, a
river's falling as its floor does, and the level that rounds to, which
its tile carries (`world::Tile::water`, `common::grid::Floor::water`). Surface and ground round to
the same steps, a surface's step covers the tiles below it and leaves the
tiles at it dry, so a dry tile has none; what is wet and what water covers
are the level's. The wire and the `Map` carry the height beside the level
(`Map::water_over`), apart from the
ground so either may arrive first, and the surface is drawn and floated on
through it: its corners met between tiles by the corner rule as the
ground's are, so a river slopes from one level to the next and stands a
face only where it falls further (`summary_mesh::build_water_mesh_region`,
`movement::water_y_under`). Beside it in each column is the tile one
afloat on it has to do with (`common::grid::stood`, at the water's
level): water met with the column's open ground instead falls off at
every roof's edge. A second rule for where the water's surface
lies puts a swimmer off the water drawn. Past the tiles each island's
water is drawn with its far ground, by the same corners (`relief`), solid,
as the tiles' water has become by their edge. Movement reads it as a floor to a
body it floats: an actor is held at the ground or at the water less its
draft, whichever is higher (`movement::support_y_from`), where it is drawn
(`surface::water_under`); the draft is its body's waterline, which its swim and
tread declare and `common::body` bakes (`ActorIdentity::draft`), its horse's
while it rides. Shallower it wades the bed, slowed; deeper it swims, at
`Setting::SwimPace`, uses no skill and gathers nothing. A body declaring none walks
the bed at any depth. Water at zero is never built: the sea is the client's one plane, and a
channel or lake surface at zero is under it. The sea lies over the ground
below zero round every island. Inland, water rises at an island's
springs, points of its cloud, and the solver pours it over the solved
tiles, lowest first, to the sea or into the mouth of a way under ground
(`Island::flooded`): a river in a bed a
level deep where the ground lets it down, a lake as high as its brim where
it does not. A mouth is a brim: a lake standing over one shuts a way that
is often the only one there is. The land is never cut for it. Water routed over anything but
the tiles themselves, the points or the plateaus, crosses ground it does
not know of, and is buried by it or trenches it.

**Shade.** The ground casts into no shadow map: its meshes are
`NotShadowCaster`, and its shadows are drawn from its heights. The
client reads the ground about the player, the tiles and each wider
level, into how high it stands against the sky toward the sun at a few
moments of its day (`common::horizon`, `client::plugins::horizon`), one
texture every lit material binds. Tiles a cliff apart are never blended,
their heights as they are looked over (`Level::height`) nor their shade
as it is drawn (`told_on_land`), or a cliff's foot is lit up to its rock.
`cel_lit` takes what `land_lit` makes of it (`shaders/horizon.wesl`), so a material that
lights by the cel light reads the ground's shade or does not build. That is
the shade on the open ground: rock over a thing shuts the sun out besides, by
one rule (`surface::shut_at`) and drawn at every stop of the slider. What is
built with the ground carries how far, a vertex in its `uv.y` and the cover in
its instance (`CoverInstance::shut`), and what moves, and water, finds it by
its place and height from the same texture (`sun_under_rock`). One that asks
`land_lit` alone is lit in a cavern as on the hill over it. The
shadow maps are for what stands on the ground: the actors through Bevy's
own queue, and the cover's models through `cover::shadow`, which draws
each stand into every map from the instance buffer the camera draws it
from. A second source of the
ground's shade, the ground in a shadow map again, puts its texels'
staircase back along every hill's shadow and darkens both at once.
How much of it is drawn is one setting, `settings::Shadows`, a slider
whose stops go by what each adds for its cost: nothing, the land's shade,
then the sun's maps one more at a time, the nearest first. So the land
shades with no map drawn, and a shader tells the sun by `horizon::is_sun`
and never by whether it casts into maps. The light's normal bias covers
the filter's half width, or a tree shades its own faces in stripes.

## Pinned system ordering

Ordering appears in about twenty places, most of it UI setup chaining off
`camera::setup` and sequencing internal to one plugin. These are the ones
that break loudly:

- `actor::do_spawn.after(renet::write_do).after(rebase_origin)`, in
  `PreUpdate` — what the server says of an actor it meets, its heading, its
  pools, a skill part way through, comes in the frame of its `Spawn`, and
  Update's readers lose what they find no actor for.
- `focus::track.after(InputSystems)`, in `PreUpdate` before the first that
  reads a key — before the keys go down it settles the last frame's order for
  this frame's presses, and 0 in the dev console is a jump too.
- `movement::do_loc.after(movement::apply_displace)` — a `Loc` that arrives
  with a slide must see the `Displacing` marker the slide inserted, or it
  snaps. The slide ends on its own time, never on the `Loc`,
  which the server sends with it.
- `camera::Follows`, in `PostUpdate` before transforms propagate — what is
  placed from where the camera or a drawn actor stands, the sky, the sea,
  the ears: in Update it reads this frame's place or the last's, as the
  executor has it, and trails or shakes. The bars and numbers over actors
  are placed there too, before the UI is laid out.
- `systems::scene`, in `SpawnScene` after Bevy's spawner — what finishes
  the meshes scenes bring, their colours, the cel light, a flash, a ghost,
  a worn piece hung from its rig. Scenes are taken away in `Update` or
  before: in `Update` a painter also meets a mesh another system has just
  despawned, and its `insert` panics.
- `cover::cull::cull.before(early_prepass)`, in `Core3d` — it empties the
  draws of hidden trees: between the prepass and the opaque pass, a tree
  would be in the depth and never coloured, a hole in its shape.
- `cover::draw::init_pipelines.after(MeshPipelineSystems)` — `MeshPipeline`
  is itself built in `RenderStartup`, so a system that clones it there finds
  no resource without the pin. Every render pipeline built on the mesh
  pipeline carries this, in Bevy's own plugins as much as ours.

`VisualPosition` needs no pin: it is run on by the clock its targets are set
by, to each fixed tick and then to where the frame falls between two
(`movement::Interpolation`), all before Update, so `actor::update` and
`camera::update` read the same `current()` in any order. Run on by whole frames
it leaps in each frame that two ticks fall in. A reader that takes the
actor's `Transform` instead sees this frame's or last frame's depending on
the executor, and the player shakes in a close frame.

Remote-entity interpolation is not its own system: `movement::apply_intent`
says where one comes to, `movement::simulate_remote` advances `Position` there
and points `VisualPosition` at it, `actor::update` renders it.

## Anti-patterns

1. **Reaching for `.after()` first.** An apparent ordering bug is usually a
   missing entity or a misread Try/Do flow. Try `commands.get_entity()`,
   `Option<&Component>`, or tracing the Try/Do path before pinning an order —
   the orderings that genuinely earn one are listed above.
2. **Forgetting renet updates.** Adding an Event or Component means updating
   both `server/systems/renet.rs` and `client/systems/renet.rs`.
3. **Spatial search for hex neighbors.** Neighbors are coordinate offsets, not
   searches: `(±1, 0), (0, ±1), (+1, -1), (-1, +1)`. Look up by key. Never scan
   rings or compute distances — banned at every scale, from macro plates to
   chunks.
4. **Testing magnitude on a tunable system.** Test shape — ordering,
   monotonicity, determinism — never exact values.
5. **Dropping world-space during `Loc` updates.** Causes teleporting and falling.
6. **A second ground function.** `common_bevy::surface` is the terrain
   surface: a tile is its whole level and the height its ground runs
   through before rounding (`common::grid::Ground`), which the wire and
   the `Map` carry beside the level. Corners stand where the tile's
   outline has them (`Map::outline`), at heights by the corner rule
   (`common::corner::meet`), which groups the cells at a corner by the
   walk between their levels (`common::grid::walked`) and places
   each group's one vertex on the heights, fans between, a vertical face
   between groups. The mesh builder places
   vertices on it and `movement::surface_y` samples it, so feet stay on
   what is drawn, and what is drawn as a face is what an edge refuses
   from below. Never blend, clamp, or smooth toward a neighbour by
   another rule. Whether a tile may be entered is whether the edge is a
   walk on tile z (`common::grid::walked`): `is_tile_blocked`, and the
   air-time in `calculate_movement`. Everything that moves an actor
   judges an edge by it, or an actor is put where it cannot leave.
7. **Mixing schedules.** Physics — `input::apply` on the server, `input::tick`,
   `movement::predict_local_player` and `movement::simulate_remote` on the
   client — belongs to the fixed schedules; anything touching `Transform`
   belongs to Update.
8. **Pop-then-push on a queue front.** Use `front_mut()` so the queue is never
   momentarily empty (INV-002).
9. **The two-product lerp on a world position.** `a.lerp(b, s)` is
   `a·(1−s) + b·s`: tens of thousands of units from the origin the two
   products round apart and the sum wanders by a float step as `s` moves,
   even with `a == b`. Interpolate a position as `a + (b − a)·s`, as
   `VisualPosition::current` does; a follower rounding on its own — the
   camera — turns that wander into the actor shaking on screen.
10. **A world-space f32 position.** `map.convert(tile) + offset` far from
    the origin keeps only float steps, and anything smaller than a step
    added to it — a tick's walk, a re-base, a joint's motion — rounds away.
    Compute in the tile's frame: the offset is the position, a neighbour is
    `map.convert(here − tile)`, a height is `(z − tile.z) × rise`, and only
    a lookup names the tile, as `calculate_movement`, `Position::rebase` and
    `RenderOrigin` do. The test is exact: the same input at the origin and
    millions of tiles out gives the same output, bit for bit. A terrain
    region's vertices and cover are built from its origin tile
    (`MeshRegionKey::origin`) and placed at its difference from the render
    origin's. The terrain shader lays its lattices on the world's tiles
    from the origin's tile (`TerrainOrigin`), so the ground's texture holds
    through a rebase.
11. **A moment as a float.** `as_secs_f32()` on an absolute game time
    keeps seconds at a day of uptime and minutes at the wall clock's size.
    A float is made from the difference of two moments, never from one.
    An absolute time is a `Moment` (`common_bevy::moment`), which has no
    float and no count; a length of time is a `Duration`.
    The world's calendar (`systems::Calendar`) lives in `RunTime::calendar`
    and reaches every client, read through `Server::wall` by the date
    (`systems::Date`), the sky and the weather; an admin may shift or
    hold it for every player at once. **A time the store keeps is a moment
    of the calendar (`systems::When`); a time that lives only in a running
    server is a `Moment` of the game clock**, the server's uptime, which
    never moves with the calendar and stays small. So moving the calendar
    moves exactly what is kept: a camp's settler and its work, a den's
    decay, when a character was last in the world. Nothing done is undone
    by it; a kept time still ahead waits. The store translates no clock,
    and keeps the calendar's own shift beside the times read on it.

## Renet event checklist

Adding an Event or Component that needs network sync:

1. Define `Event` in `common-bevy/message.rs`, and name it in
   `Event::ent_mut`, which the compiler asks for: the wire exchanges that
   entity's id, client's for server's, in one place
2. `server/systems/renet.rs`: name it in `write_try`'s list to take it from
   a client, in `route` to say who a `Do` is sent to
3. `client/systems/renet.rs`: name it in `write_do`'s list to take it from
   the server, in `send_try`'s to send it, plus the label in
   `get_message_type_name`. An event naming a second entity exchanges that
   one beside the list, as `UseAbility` does its target
4. Component sync needs the `Component` enum, its arm in
   `Component::insert_into` and its label in `get_message_type_name`; and
   `server::systems::world::generate_actor_spawn_events` where a client that
   meets the actor late must have it
