# world-viewer

Renders the world to an image, from above, with the islands' clouds marked
over it; draws a scenario of hubs; and shows the world's ground in 3D. It
builds the world the server reads, so the same seed gives the same world.

## Run

```bash
cargo run --bin world-viewer -- --format png --output island.png
cargo run --bin world-viewer -- --centre +400,0 --radius 900 --scale 2 --format png
cargo run --bin world-viewer -- --help
```

Defaults: centred on the haven, radius 600 world units, one world unit a
pixel, QOI to `world.qoi` (`--format png` writes `world.png`), views
`ground,cloud`. Renders made for review land under `proofs/world-viewer/`
at the repo root, ignored by git, the way the assets repo keeps its proof
sheets.

## Views

| View | Draws |
|------|-------|
| `ground` | each tile's height on a ramp, lit from the north-west at true scale, the sea by its depth, rivers and lakes blue |
| `cloud` | over what is beneath, each island's ways as lines and its points as dots: a peak white, a landing yellow, a den red, a crag grey, a spring blue |
| `hubs` | a scenario of hearths, below |

Views stack bottom to top in the order given: fills first, markers as
overdraw. Markers and lines use hues no fill uses, so overdraw reads as
overdraw.

The ground is read a tile at a time, as the game reads it (`World::tile`).
The cloud view reads the islands themselves (`World::island`): the points
an island was solved from and the ways the solver laid. A view never works
the ground out again by a rule of its own.

## Hubs

```bash
cargo run --bin world-viewer -- --layers ground,hubs --radius 130 --scale 0.5 --format png --steps     --hearth +70,0:30 --hearth +70,14 --hearth +55,6:60 --hearth +38,4:20
cargo run --bin world-viewer -- --layers hubs --radius 2600 --scale 5 --format png     --hearth +900,0:300 --hearth +-1600,-600:1000
```

The `hubs` view draws a scenario: each `--hearth <q>,<r>[:<players>]` is
built in the order given, with that many players at home at it, and the
game's own rule (`common_bevy::hubs`) settles them. A `+`
before the tile counts it from the haven's. A hearth named again is not
built again: the players at home at it become the number given, so a hub
is seen losing them. The view centres on the haven unless `--centre`
names another tile, with a `+` from the haven's too.

| Drawn | Is |
|-------|----|
| a filled, outlined shape in a hub's hue | its core: the ground round each of its hearths, less the further the hearth stands from the centre |
| a thin outline in the same hue | how far its influence reaches |
| a white wash | every hub's influence together, whiter the stronger |
| a dotted outline | the core a hearth would hold alone, so what a hub took in shows inside it |
| a white dot, a line from it | a hearth, and the hub it is a home in |
| a ringed dot | a hub's centre |
| gold: a ringed dot, an outline, a thin outline | the haven, which is no hub: its point, the ground its guard keeps, and how far its influence reaches |

`--steps` writes a picture for each hearth built, `<output>-00`, `-01`
and on, so a hub is seen growing, taking another in and shedding its
far side; the log says which hubs became one and which hearth a hub let
go. Alone, with no other view under it, `hubs` reads no
world.

## 3D

```bash
cargo run --bin world-viewer -- 3d
cargo run --bin world-viewer -- 3d --centre 1060,9566 --radius 384 --level 9
cargo run --bin world-viewer -- 3d --bearing 120 --pitch 40 --distance 200 --shot proofs/world-viewer/slope.png
HAVEN=<q>,<r> cargo run --bin world-viewer -- 3d
```

The view centres on the haven, which `HAVEN` moves for the viewer as for
the server; `--centre` names another tile.

A live window on the world's ground round a tile, `--radius` tiles either
way, each level of detail drawn as its own hex cells by the game's mesh
builders: the corner rule, faces as walls, the ground dark under rock,
rivers and lakes as the game draws them, the sea one plane. A level is built over the area the first time it is shown,
and kept.

| Control | Does |
|---------|------|
| 1–5 | the level: tiles, 3, 9, 27, 81 |
| X | the sea on or off |
| C | faces highlighted red |
| L | the islands' ways overlaid |
| left click | a tile read: its island, ground, what is under it, its cover and its den |
| right drag, middle drag, wheel | orbit, pan, zoom; WASD pan, Q and E turn |
| P | a screenshot to `proofs/world-viewer/` |

`--shot` takes the first view and exits.
