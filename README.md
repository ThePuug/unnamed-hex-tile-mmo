# Unnamed Hex Tile MMO

A multiplayer game by [Yasno Games](https://yasno.games), in Rust on
[Bevy](https://bevy.org).

## Programs

Run one with `cargo run --bin <name>`.

| Name | What it is |
|------|------------|
| `client` | The game |
| `console` | The admin console: starts, stops and restarts the server, and shows its metrics, settings and players |
| `server` | The game's server, which only the console starts |
| `arena` | Fights creatures against each other with no server or window, to balance combat |
| `world-viewer` | Draws the world to an image, or in 3D in a window |
| `metrics` | Records what the server and client measure, and reads it back |
| `music-player` * | Plays the game's music, composed as it plays. Needs a SoundFont: `$SOUNDFONT` or `~/soundfonts/GeneralUser.sf2` |
| `voice` * | Speaks a line in one of the game's languages to a WAV: `-- "well met, stranger" --people catkin` |

Those marked * build from a plain clone. The others read `assets/` as they build,
a submodule that is a private repo, and the server keeps its world in PostgreSQL.

[CONTRIBUTING.md](CONTRIBUTING.md) has what each platform needs, and
[AGENTS.md](AGENTS.md) how to set up the database and the rules the code keeps.
