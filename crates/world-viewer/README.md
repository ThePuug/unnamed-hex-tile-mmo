# world-viewer

Renders the world to an image three ways: the event stack composed from a
bird's eye, one event's published index on its own, or one event's own
output at each tile. It builds the stack the server runs, so the same seed
gives the same world, and logs what each layer of it cost.

## Run

```bash
cargo run --bin world-viewer -- --layers elevation,thrusting-fronts --radius 5000 --format png --output terrain.png
cargo run --bin world-viewer -- --layers elevation,forest --radius 30000 --scale 16
cargo run --bin world-viewer -- --layers hillshade,contribution --event scarp --radius 1500 --scale 2
cargo run --bin world-viewer -- --help
```

Defaults: centre (0, 0), radius 15000 world units, 8 world units per pixel,
QOI to `world.qoi` (`--format png` writes `world.png`), view `elevation`.
A picture reads the world at the water layer's level as wide as a pixel, the
widest of 243, 81, 27, 9 and 3 tiles that a pixel holds, and at the tiles
under three to a pixel: the same ground the game draws at that distance,
and a wide picture costs its pixels and not every tile under them. The
`contribution` view reads the tiles whatever the scale.
Renders made for review land under `proofs/world-viewer/` at the repo root,
ignored by git, the way the assets repo keeps its proof sheets.

## Summaries

```bash
cargo run --bin world-viewer -- summaries
cargo run --bin world-viewer -- summaries 106898,-7785
```

Makes the summaries the server sends a player standing at a tile, the
haven by default, as the server makes them: each band's regions round the
tile, a region's cells made ready together and then read, the finest band
first. It prints how long each band took and how many of its summaries
hold water, for timing what the water layer's far levels cost.

## Hubs

```bash
cargo run --bin world-viewer -- --layers elevation,hubs --radius 130 --scale 0.5 --format png --steps     --hearth +70,0:30 --hearth +70,14 --hearth +55,6:60 --hearth +38,4:20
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
world and renders a continent in seconds.

## 3D

```bash
cargo run --bin world-viewer -- 3d
cargo run --bin world-viewer -- 3d --centre 107289,-7677 --radius 384 --level 9 --surface dry
cargo run --bin world-viewer -- 3d --look 107345,-7665 --bearing 120 --pitch 40 --distance 200 --shot slope.png
HAVEN=<q>,<r> cargo run --bin world-viewer -- 3d
```

The view centres on the haven, which `HAVEN` moves for the viewer as for
the server; `--centre` names another tile.

A live window on the world's ground round a tile (the haven by default),
`--radius` tiles either way, each water layer level drawn as its own hex cells by
the game's mesh builders: the corner rule, faces as walls, water as the
game draws it. A level is built over the area the first time it is shown,
and kept per level and surface until the parameters are reloaded.

| Control | Does |
|---------|------|
| 1–5 | the level: tiles, 3, 9, 27, 81 |
| Z | the surface: the geology's water layer, that layer dry, the world the game serves (`stack`), its sea one plane and its ground dark under rock |
| X | water on or off |
| C | faces highlighted red |
| L | the level's lines overlaid, each at its floor |
| left click | a tile read at every level: its cell, height, dry height, cut, the cut handed down, water, and the line governing its valley with its floor, catchment and the level it was born at |
| right drag, middle drag, wheel | orbit, pan, zoom; WASD pan, Q and E turn |
| R | the water layer's parameters read again from `--params` (`water.params`) and the world built anew |
| P | a screenshot to `proofs/world-viewer/` |

The water layer's top is built at launch and at every reload. `--shot` takes
the first view and exits; with `--then-reload <file>` it reloads from that
file first, for timing a reload.

## Views

| View | Reads | Draws |
|------|-------|-------|
| `elevation` | composite | the composed surface on the terrain shader's ramp, slope-shaded |
| `hillshade` | composite | the composed surface in grey, lit from the north-west at true scale: the cuts a few z deep that the ramp shows as one colour |
| `contribution` | one layer's output | the height `--event`'s query adds at each tile over what is drawn beneath, red where it raises and blue where it cuts, by the square root of its share of the largest in view |
| `plate-edges` | plate index | every edge of the plate graph along its chain, drawn where a tile reads it through the warp, coasts white and interior edges grey, a dot at each seed |
| `boundaries` | motion index | each edge along its chain: hue by regime, width by convergence, a tick toward the plate going under |
| `thrusting-fronts` | motion index | every convergent edge along its chain, ticks onto the overriding plate, longer for a harder edge: what thrusting builds on |
| `forest` | composite | each tile's cover over what is drawn beneath: the canopy's green by fullness, pine blue-green, deciduous green, scrub olive |
| `stands` | stand index | the density the stands give each position, in four plain bands (open, thin, half, closed) over what is drawn beneath: where the woods are and where they open, without the tiles' own draws; the treeline is the tile's, and not in it |

Views stack bottom to top in the order given: fills first, markers as
overdraw.

Every render logs what each layer cost making its tiles: how many times its
deform, prepare and query ran, the time in its own code in each, and the
cells of the layers beneath that its reads deformed, with the time those
took. A layer's cells no layer pulled were deformed by the tiles themselves.
The first tile in a fresh stack pays for every cell under it, so a viewport
of a few pixels reads what one first tile costs.

`--lod <r>` renders the viewport as the client draws a distance band
instead of the views: summaries of radius `r` (the water layer is 1, 4, 13, 40;
0 is the tiles), each the height and water the seven-sample rule selects
from tiles read through the whole stack, on the elevation ramp with water
in blue by depth. It logs what the band cost — the first tile, then the
summaries and their samples, as wall time over every core — and shows what
survives it. The unique summaries are the pixels' count, so
match `--scale` and `--radius` to the band, or a fine band over a wide
viewport is a full-resolution render.

`--lod <r> --courses` draws the band's rivers as lines in place of the
parts' wetness: each river along its course at its bed's width
(`Composite::courses`), one narrower than a pixel fading by the share of
the pixel it crosses, and a river too wide for the band's level along the
course of the level that draws its channel. A summary wet in every part, a
lake, is still drawn whole. The game draws no band this way.

## What a view may read

A view of the world is one of three kinds. The `hubs` view is of no
layer: it asks `common_bevy::hubs` what holds each tile and how strong the
influence is there, and derives nothing of its own.

- **A composite view** reads tiles through the composite and nothing else. It
  is the bird's eye: what the stack composes at each tile, every layer's
  contribution in. It pays the whole stack per tile, so it materialises the
  tiles under the pixels in view, once, and never a bounding box of tiles.
- **An index view** reads one event's published index and nothing else, from
  the registry through `Composite::with_indexes` after the tiles under the
  viewport are materialised, because deform is what fills an index.
- **A layer view** reads one event's output at each tile, through
  `Composite::outputs_at`: what the event's query returned there, before the
  composite folded it in. It materialises the tiles as a composite view does,
  and the composed tile comes with the outputs.

A view never re-derives an event's quantity, and never calls a layer's own
functions: a field a layer computes is seen only as the tiles it composes
into, its query's output at a tile, or the index it publishes (INV-009). A view that recomputes is a second
implementation, and it drifts; a view that reads a layer directly is a
bypass that becomes load-bearing.

A view never reaches into the composite's internals. Cells, caches and deform
order are the framework's; a view sees the registry, the tiles, each layer's
output at a tile, and the cost the composite reports.

## When a view is added

- An event gets a view for each index it publishes, before the event is
  judged. The viewer is how a layer is judged; a field with no index is
  judged through its own output in a layer view.
- A second view of the same product is added only when it answers a question
  the first cannot. The doc comment on the view names the question.
- A composite view exists per composed tile quantity. Elevation is one; tags
  get one the day a layer writes a tag.
- When a product is deleted, its view is deleted in the same commit.

Not added: a view of a tunable, of an intermediate the event does not expose,
or of anything the game never reads.

## Colour

- `elevation` uses the terrain shader's ramp, stop for stop, so the viewer and
  the game read a height the same way. Change one and change the other.
- One hue per quantity. Where a quantity has a sign, hue carries the sign and
  saturation or width carries the magnitude, so a chain of boundaries reads as
  one sign along its length.
- Markers and lines use hues no fill uses, so overdraw reads as overdraw.

## The stack

The stack is built here and in the server's registry, in the same order. A
layer added to one is added to the other in the same commit, or the composite
views show a world the server does not generate.
