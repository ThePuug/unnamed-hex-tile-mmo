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
| `cloud` | over what is beneath, each island's ways as lines and its points as dots: a peak white, a landing yellow, a den red, a crag grey, a spring blue, where a bridge may stand orange |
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
| a filled, outlined shape in a hub's hue | the ground it holds, the outline its wall |
| a thin outline in the same hue | how far its influence reaches |
| a white wash | every hub's influence together, whiter the stronger |
| a white dot, a grey dot | a home a player lives in, and anything else that stands in it |
| a ringed dot in its hue | its hearth |
| gold: a ringed dot, an outline | the haven, which is no hub: its point, and the ground its guard keeps |

`--steps` writes a picture for each hearth built, `<output>-00`, `-01`
and on, so a hub is seen growing as players come to it and shrinking as
they go; the log says how each hub stands at each, and which hearth was
not built because a hub holds the ground it would. Alone, with no other view under it, `hubs` reads no
world.

## 3D

```bash
cargo run --bin world-viewer -- 3d
cargo run --bin world-viewer -- 3d --centre 0,0 --radius 384 --relief 0.002
cargo run --bin world-viewer -- 3d --bearing 120 --pitch 40 --distance 200 --shot proofs/world-viewer/slope.png
HAVEN=<q>,<r> cargo run --bin world-viewer -- 3d
```

The view centres on the haven, which `HAVEN` moves for the viewer as for
the server; `--centre` names another tile.

A live window on the world's ground round a tile, `--radius` tiles either
way, drawn by the game's mesh builders: as the tiles, by the corner rule,
faces as walls, the ground dark under rock, rivers and lakes as the game
draws them; or as the far ground, one mesh thinned by its distance from
the camera, `--relief` saying how much. The sea is one plane. The tiles are
built the first time they are shown and kept; the far ground is built again
from where the camera stands each time it is asked for.

| Control | Does |
|---------|------|
| 1, 0 | the tiles, the far ground |
| X | the sea on or off |
| C | faces highlighted red |
| L | the islands' ways overlaid |
| left click | a tile read: its island, ground, what is under it, its cover and its den |
| right drag, middle drag, wheel | orbit, pan, zoom; WASD pan, Q and E turn |
| P | a screenshot to `proofs/world-viewer/` |

`--shot` takes the first view and exits.
