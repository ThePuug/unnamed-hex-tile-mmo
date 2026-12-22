# Contributing

How to build and run the project. Not architecture or design — see `AGENTS.md` for codebase constraints and conventions, and `design/` in the `yasnogames/internal` repo (sibling checkout `../internal`, `projects/unnamed-hex-tile-mmo/`) for system specs.

## Prerequisites

### Windows (Native)

The primary development environment. You need:

- [Rust toolchain](https://rustup.rs/) (install via `rustup`)
- Visual Studio Build Tools (installed automatically with rustup on Windows)

### WSL / Linux

Required for running headless tools like `world-viewer` on Linux, or for cross-platform validation.

Install the Rust toolchain:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

Install system dependencies:

```bash
sudo apt update
sudo apt install -y clang mold pkg-config libasound2-dev libudev-dev
```

**Why these packages?**

| Package | Reason |
|---------|--------|
| `clang` | Linker and C compiler required by several Rust crates |
| `mold` | Fast linker configured in `.cargo/config.toml` for faster builds |
| `pkg-config` | Locates system libraries needed by native dependency crates |
| `libasound2-dev` | ALSA headers required by `alsa-sys` (Bevy audio dependency) |
| `libudev-dev` | udev headers required by Bevy's input/gamepad subsystem |

## Build and Run

```bash
git submodule update --init   # assets/ is the private assets repo; ask for access
cargo build                  # Build everything
cargo run --bin console      # Run the admin console, which starts the server
cargo run --bin client       # Run client (requires display)
```

## Development Tools

### world-viewer

Renders the world the server reads to an image, headless, or in 3D in a window, for looking at its ground without running the client.

```bash
cargo run --bin world-viewer -- --layers ground,cloud --radius 900 --scale 2 --format png --output world.png
```

Its views and what each draws: `crates/world-viewer/README.md`.

See `cargo run --bin world-viewer -- --help` for all options.

### assets

The `assets/` submodule is the private `unnamed-hex-tile-mmo-assets` repo: every asset the client loads, and the generators that make them (`texgen`, `modelgen`). It is its own Cargo workspace; build and run the generators from inside it, where its `AGENTS.md` and the crate READMEs say how. Blender 5.2 is needed there, not here.

### console

The admin console: a page of metrics for the server and for a client built with `admin`, and the Control page, which changes the server's settings and starts, stops and restarts it. Nothing else starts a server. It needs the PostgreSQL that `AGENTS.md` says how to make.

```bash
cargo run --bin console
```

## Project Structure

See [AGENTS.md](AGENTS.md) for code organization, invariants, anti-patterns, and comment style.
