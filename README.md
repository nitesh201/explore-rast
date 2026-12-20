# explore-rast

A small Rust/wgpu rendering testbed that runs in the browser through WebAssembly.
It owns GPU initialization and frame submission, with egui overlaid for debugging.
The scene is a seeded dungeon with a tile editor, an orbit camera for inspection,
and a first-person walkthrough with wall collision.

## Setup

Install [rustup](https://rustup.rs/) and Python 3 on the development machine.
The checked-in toolchain file selects Rust 1.95.0, rustfmt, Clippy, and the
`wasm32-unknown-unknown` target without changing your global Rust default.

```sh
cargo install trunk --version 0.21.14 --locked
trunk build
python3 -m http.server 8080 --bind 127.0.0.1 --directory dist
```

Trunk builds the WASM and generates the JavaScript glue in `dist/`. The first
build needs network access for dependencies and matching wasm-bindgen tools.
No Node.js installation or JavaScript package manager is needed.
If your shell exports `NO_COLOR=1`, use `NO_COLOR=true trunk build` (and likewise
for release builds); this Trunk version expects a boolean value for that setting.

On the Mac running Chrome, forward the server's port (replace the SSH target):

```sh
ssh -N -L 8080:127.0.0.1:8080 <user>@<development-host>
```

Open **http://localhost:8080** in Chrome. Keep both the server and SSH connection
running. Rendering uses the Mac's GPU; the development machine only builds and
serves files. Browser localhost is a secure context, as WebGPU requires.
Opening an HTTP URL with the remote host's IP instead will generally disable
WebGPU. HTTPS is another deployment option, but is not needed for this workflow.

After editing Rust or WGSL, run `trunk build` again and refresh Chrome. Use
`trunk build --release` for an optimized bundle. Settings reset on refresh.
`cargo run` only prints browser startup guidance; there is no native viewer yet.

## Dungeon workshop

- **Generate** builds a reproducible 40 × 40 dungeon from the numeric seed.
  **Next seed** increments the seed and generates another layout. Fourteen
  rectangular rooms are connected by L-shaped corridors; rooms may overlap.
- In **Edit**, select **Floor**, **Wall**, or **Spawn**, then click or drag on
  the overhead map. The 3D geometry updates immediately. Green marks spawn.
  The outer wall and spawn tile cannot be erased. Spawn can only be placed on
  floor. Manual edits may disconnect rooms; generation produces connected floor.
- Outside the panel, left-drag to orbit the scene and scroll to zoom.
- Choose **Walk** to start at spawn. Use **WASD** or **arrow keys** to move,
  and **left-drag outside the panel** to look around. Yellow on the map shows
  your position and facing direction. Movement stays on the floor and slides
  along walls; there is no jumping or gravity. Walk mode disables tile editing.
- **Esc** or **Edit** returns to editing. **Reset view** restores the orbit camera
  and resets the player to spawn. Generating a layout also resets the player.
- Expand **Lighting & diagnostics** to adjust wall color, light direction,
  intensity, and background. Colors are linear RGB; output uses an sRGB view.
  Frame interval and FPS are smoothed browser timings, not GPU timings.

Edits live in memory and reset on refresh. Generating replaces manual edits;
using the same seed recreates the generated layout, not those edits. Save/load,
undo/redo, 3D picking, doors, and multiple floors are not implemented.

The canvas follows the viewport and device pixel ratio, including Retina screens.
Resolution is bounded by the GPU's maximum texture size. UI interactions are
consumed before camera input.

## Code map

| Module | Responsibility / first place to edit |
| --- | --- |
| `src/main.rs` | Browser entry point and panic reporting |
| `src/app.rs` | Canvas/window lifecycle, async startup, input, redraw scheduling |
| `src/renderer.rs` | GPU resources, uniform uploads, scene/UI passes, submission |
| `src/world.rs` | Tile grid, seeded generation, editing rules, circle/wall collision |
| `src/scene.rs` | Dungeon geometry, orbit/walk cameras, player movement, settings |
| `src/scene.wgsl` | Vertex transforms and ambient/directional diffuse lighting |
| `src/ui.rs` | Overhead tile editor, generation controls, browser frame statistics |
| `index.html` | Canvas, loading/error message, minimal browser shell |

For each frame, the app forwards input to egui first. The renderer acquires the
canvas texture, builds the editor UI, rebuilds changed dungeon geometry, updates
movement and uniforms, draws the scene with depth testing, draws egui, submits
the encoder, and presents.
Recoverable surface problems recreate/reconfigure the surface; fatal GPU errors
stop drawing and show a message with a reload instruction.

The world is right-handed with Y up and WebGPU depth in 0..1. Wall faces have
separate vertices for flat normals; geometry uses 32-bit indices. The tile grid
is shared by generation, editing, rendering, and collision. Geometry is rebuilt
only after tile changes and uploaded into reusable GPU buffers. Collision checks
a circular player footprint against
nearby wall tiles, with small movement steps to prevent tunneling. CPU uniform
layouts explicitly match WGSL.
The shader's normal transform assumes rotation/translation; introduce an inverse
transpose normal matrix if adding nonuniform scaling.

To experiment, change the shader or geometry directly. To add a compute pass,
create its resources/pipeline in the renderer and record it at the marked point
before the scene pass. The renderer deliberately keeps its encoder and GPU
objects accessible within the module. There is no render graph or engine trait
layer to work around.

## Checks

```sh
cargo fmt --check
cargo test --locked
cargo check --locked --target wasm32-unknown-unknown
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown -- -D warnings
trunk build --release
```

Native unit tests cover repeatable and connected generation across 100 seeds,
map boundaries and spawn protection, collision and wall sliding, movement speed
and heading, mesh winding, camera bounds, and WebGPU projection conventions.
The WASM checks compile the actual application; native checks alone do not.

On the target Mac, verify generation and seed repeatability, painting all three
brushes (including fast drags), immediate geometry updates, and the fixed outer
wall/spawn protection. Enter Walk and check movement, looking, corner collision,
wall sliding, Esc, and resetting to spawn. Check that typing a seed does not move
the player and that switching tabs clears held movement. Also verify orbit/zoom,
lighting controls, UI input capture, resize, Retina scaling (including display
changes), and a rebuild/refresh through the SSH tunnel. Open DevTools and check
for GPU errors.
Also verify a WebGPU-disabled browser shows a useful message instead of a blank
page. The presence of Chrome alone does not guarantee an available GPU adapter;
check hardware acceleration and `chrome://gpu` if startup fails.

## Boundaries

The initial target is WebGPU in Chrome on macOS / Apple M2 Max. No optional GPU
features are requested. Native hosting, WebGL fallback, external assets, shadows,
compute demonstrations, shader live reload, saved settings, docking, and GPU
profiling are deferred. The code stays in one crate with concrete types; extract
reusable engine interfaces when experiments establish what they need to be.
