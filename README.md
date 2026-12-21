# explore-rast

A small Rust/wgpu rendering testbed that runs in the browser through WebAssembly.
It owns GPU initialization and frame submission, with egui overlaid for debugging.
The scene is a seeded dungeon with a tile editor, an orbit camera for inspection,
and a first-person walkthrough with wall collision. Other stages show smooth
curved shapes and seeded terrain, city, and forest scenes. Screen-space line art
(Canny edges on depth and normals) is drawn in a configurable style: width,
calligraphy, dashes, and wobble.

The latest `main` runs at **https://nitesh201.github.io/explore-rast/** (Chrome
with WebGPU). See [Deployment](#deployment).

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
No Node.js installation or JavaScript package manager is needed to build; the
optional browser smoke test uses Node.js (see Checks).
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
`trunk build --release` for an optimized bundle. Settings reset on refresh unless
they are in the URL (see [Configure a run](#configure-a-run)).
`cargo run` only prints browser startup guidance; there is no native viewer yet.

## Dungeon workshop

- **Stage** switches between the **dungeon** and the **gallery**: a torus, a
  torus knot, a rounded box (superellipsoid), and a bumpy sphere on a floor,
  for line art on curved silhouettes. It also offers procedurally generated
  scenes, each built from its own **Seed** (**Generate**, **Next seed**):
  - **terrain**: hills, ridged mountains, terraced mesas, and rocks. It shows
    grazing silhouettes, smooth slopes against sharp creases, and depth edges that
    weaken with distance.
  - **city**: a 5 × 5 street grid whose blocks split into lots with stepped towers,
    ledges, cornices, rooftop tanks, and dashed road markings. It shows creases at
    many scales and long parallel lines.
  - **forest**: branching broadleaf trees and stacked-cone conifers on rolling
    ground, with many thin, overlapping silhouettes.

  These stages and the gallery can only be orbited, and the editing and walking
  controls below apply to the dungeon. The procedural seed is separate from the
  dungeon's, so reseeding a scene keeps dungeon edits.
- **Generate** builds a reproducible 40 × 40 dungeon from the numeric seed.
  **Next seed** increments the seed and generates another layout. Fourteen
  rectangular rooms are connected by L-shaped corridors; rooms may overlap.
- **Props** scatters that many random shapes on the floor (default 30): cubes,
  spheres, cylinders, and cones, plus the gallery's tori, knots, rounded boxes,
  and blobs; **Scatter** rerolls them. Props block movement but
  never cut off floor: they stand only in open tiles, never next to each other
  or on spawn, and painting a wall beside one removes it. The map shows them as
  dots.
- In **Edit**, select **Floor**, **Wall**, or **Spawn**, then click or drag on
  the overhead map. The 3D geometry updates immediately. Green marks spawn.
  The outer wall and spawn tile cannot be erased. Spawn can only be placed on
  floor. Manual edits may disconnect rooms; generation produces connected floor.
- Outside the panel, left-drag to orbit the scene and scroll to zoom.
- Choose **Walk** to start at spawn. The mouse is captured and moving it looks
  around; use **WASD** or **arrow keys** to move. Yellow on the map shows your
  position and facing direction. Movement stays on the floor and slides along
  walls; there is no jumping or gravity. Walk mode disables tile editing.
- In Walk mode, the first **Esc** frees the cursor (the view still follows it
  over the scene; click the scene to capture it again), and a second **Esc**, or
  **Edit**, returns to editing. **Reset view** restores the orbit camera
  and resets the player to spawn. Generating a layout also resets the player.
- **Lighting** adjusts light direction, intensity, and ambient. **Colors** sets
  wall, floor, and background colors (linear RGB; output uses an sRGB view).
  **Stylization** picks the **Shading** mode: **lambert** (diffuse light times
  surface color) or **cel** (the default), monochrome cel shading where diffuse
  light snaps to evenly spaced **Bands** (2–6), surface colors are ignored, and
  the background turns gray.
  **Line art** finds lines by Canny edge detection on two sources: depth jumps
  give silhouettes and normal changes give creases (wall corners, cube edges).
  Each source has its own toggle and Low/High hysteresis thresholds.
  **Stroke style** sets how they are drawn: color, **Width**, **Crease weight**
  (width of normal-edge lines relative to depth-edge lines), **Calligraphy**
  (width follows direction, as with a broad nib held at **Nib angle**; lines
  along the nib are thinnest), **Dashes** (dash and gap lengths in pixels, with
  random **Jitter** shortening dashes), **Wobble** (lines wave sideways:
  amplitude, wavelength, and a blend from a regular sine to smooth noise), and
  **Boil** (re-seeds the noise every N frames). Every effect is off at 0; the
  defaults draw plain 1-pixel lines and **Plain lines** restores them. Each kept
  edge pixel draws a disc as wide as its line, so lines are at most 15 pixels
  wide. Lines are found per pixel, not traced as strokes: dashes follow the
  edge's local direction and stay aligned only along straight edges, and
  patterns stay put on screen as the camera moves. **Debug views** swaps the
  final image for the detected edges (red depth, cyan normals, white both, gray
  for weak edges that were dropped), the blurred depth, or the blurred normals,
  which helps when tuning thresholds.
  **Diagnostics** shows smoothed browser frame timings (not GPU timings), the
  canvas size, and the adapter.
- **Link to this setup** writes the seed, mode, and configurable settings into
  the address bar, so reloading or sharing the URL starts the same setup.
  **Reset settings** returns every settings panel (lighting through debug views)
  to its defaults; the layout, edits, and camera are kept.

Edits live in memory and reset on refresh. Generating replaces manual edits;
using the same seed recreates the generated layout, not those edits. Save/load,
undo/redo, 3D picking, doors, and multiple floors are not implemented.

The canvas follows the viewport and device pixel ratio, including Retina screens.
Resolution is bounded by the GPU's maximum texture size. UI interactions are
consumed before camera input.

## Configure a run

Query parameters set the starting state, e.g.
`http://localhost:8080/?seed=7&mode=walk&ambient=0.3`.

| Parameter | Effect |
| --- | --- |
| `stage=dungeon\|gallery\|terrain\|city\|forest` | What is on stage (default dungeon); `mode=walk` only works in the dungeon |
| `seed=N` | Generate the dungeon and the procedural stages from seed N (default 1) |
| `mode=edit\|walk` | Start editing (default) or walking from spawn |
| `props=N`, `prop_seed=N` | Prop count (default 30) and the seed to scatter them from (default: `seed`) |
| `light=x,y,z` | Direction toward the light |
| `intensity=F`, `ambient=F` | Light intensity and ambient level |
| `shading=lambert\|cel`, `bands=N` | Shading mode, and the cel band count (N ≥ 2) |
| `depth_edges=off\|L,H`, `normal_edges=off\|L,H` | Turn a line-art source off, or set its Low/High thresholds (0 < L ≤ H) |
| `width=PX`, `crease_weight=F` | Line width, and normal-edge width relative to depth edges |
| `calligraphy=A[,DEG]` | Calligraphy amount (0–1), optionally the nib angle |
| `dash=off\|DASH,GAP`, `jitter=F` | Dash and gap lengths in pixels; dash jitter (0–1) |
| `wobble=PX[,WAVELENGTH[,NOISE]]` | Wobble amplitude, wavelength in pixels, sine-to-noise blend (0–1) |
| `boil=N` | Re-seed noise every N frames (0 = still) |
| `view=shaded\|edges\|depth\|normals` | Final image or a debug view |

Unknown parameters and bad values are reported as console warnings and ignored.
Parameters are a chosen subset of `Settings`, defined in `src/config.rs`; tile
edits are never encoded, since links regenerate from the seed.

## Code map

| Module | Responsibility / first place to edit |
| --- | --- |
| `src/main.rs` | Browser entry point and panic reporting |
| `src/app.rs` | Canvas/window lifecycle, async startup, event routing, frame order |
| `src/input.rs` | Keys, Esc, orbit drags and zoom, Walk-mode mouse look and pointer capture |
| `src/settings.rs` | Every runtime tunable, grouped (`Lighting`, `Look`, `Stylization`, `LineArt`, `StrokeStyle`, `Debug`), with defaults |
| `src/config.rs` | URL query parameters ↔ settings and start options |
| `src/world/mod.rs` | Tile grid, seeded generation, editing rules, circle/wall collision |
| `src/world/props.rs` | Prop types, placement rules, prop collision |
| `src/scene/mod.rs` | Scene state: stage, world, edit/walk mode, player movement |
| `src/scene/camera.rs` | Orbit camera, projection, clip planes |
| `src/scene/mesh.rs` | CPU meshes: walls, floor, props, gallery shapes, box and tube primitives (`Geometry` with named index ranges) |
| `src/scene/procedural/` | Seeded terrain, city, and forest builders, the shared heightfield ground, and gradient noise |
| `src/render/renderer.rs` | Device, canvas surface, resize, frame encoding and submission |
| `src/render/scene_pass.rs` | Scene pipeline, mesh buffers, per-draw uniforms, draws (color + normals + depth) |
| `src/render/post.rs` | Screen-space passes: `Target` (every offscreen texture) and the `PASSES` table |
| `src/render/uniforms.rs` | CPU mirrors of WGSL uniform structs (tested against the WGSL) |
| `src/shaders/` | WGSL; `scene.wgsl` transforms and lights (or cel-shades) the world; `post.wgsl` blur, Canny, hysteresis, styled lines over the scene |
| `src/ui/` | Debug window: `editor.rs` (modes, seed, map), `panels.rs` (one per settings group) |
| `scripts/smoke.sh` | Headless-Chrome browser check (see Checks) |
| `index.html` | Canvas, loading/error message, minimal browser shell |

Each frame, the app forwards input to egui first, then runs the UI (which may
edit the scene and settings), advances the player, and hands the scene, the
settings, and the tessellated UI to the renderer. The renderer rebuilds changed
geometry, writes uniforms, draws the scene with depth testing, runs the
screen-space passes, draws egui, submits, and presents. It never mutates the
scene.
Recoverable surface problems recreate/reconfigure the surface; fatal GPU errors
stop drawing and show the first error with a reload instruction.

The world is right-handed with Y up and WebGPU depth in 0..1. Wall faces have
separate vertices for flat normals; geometry uses 32-bit indices. Vertices carry
a color multiplied by the draw's uniform color: white for walls and floor, the
prop's own color for props, which are built in world space (with an inverse
transpose normal matrix for their non-uniform scale). The tile grid
is shared by generation, editing, rendering, and collision. Geometry is rebuilt
only after tile or prop changes and uploaded into reusable GPU buffers, which grow
when props need more room. Collision checks a circular player footprint against
nearby wall tiles and prop circles, with small movement steps to prevent
tunneling.
The shader's normal transform assumes rotation/translation; introduce an inverse
transpose normal matrix if adding nonuniform scaling.

## Experimenting

There is no render graph or engine trait layer to work around: change shaders,
geometry, and passes directly. Common changes:

- **Add a tunable.** Add the field and its default to its group in
  `src/settings.rs` and a widget in that group's function in `src/ui/panels.rs`.
  If a shader reads it, add a field to the uniform struct in
  `src/render/uniforms.rs` and to the WGSL struct of the same name; the
  `uniform_layouts_match_wgsl` test fails until sizes and offsets agree. To make
  it reproducible from links, add it to `apply_query` and `to_query` in
  `src/config.rs`.
  Fields are named scalars and vectors; a scalar after a `vec3` fills its fourth
  slot, and the explicit `_padding` rounds the size up to 16 bytes.
- **Add a shading mode.** Add a `Shading` variant (and to `ALL`, with a `name`)
  in `src/settings.rs`, a `SHADING_<NAME>` constant equal to its `index` and a
  `case` in `fs_main` in `src/shaders/scene.wgsl`, and a hint in the
  `stylization` panel. The `shading_constants_match_wgsl` test checks the
  constants; the URL and UI pick the mode up from `ALL`.
- **Add a screen-space pass.** Write a fragment entry point in
  `src/shaders/post.wgsl`, add a row to `PASSES` in `src/render/post.rs`
  naming its input and output `Target`s, and add a `Target` variant (binding,
  format, label) for any new texture. Passes run in table order after the scene
  pass; the last one writes `Target::Output`, the canvas.
- **Add another kind of pass.** Put the WGSL in `src/shaders/` (tests validate
  every file there). Create its pipeline and resources in a new `src/render/`
  module, following `scene_pass.rs`, and encode it in `Renderer::draw` in
  `src/render/renderer.rs`. Compute work goes at the marked point before the
  scene pass. Note that the tests use naga, which accepts some WGSL that
  Chrome rejects; run `scripts/smoke.sh` to catch those.
- **Try a configuration.** Use URL parameters, or set things in the UI and
  press **Link to this setup**. `scripts/smoke.sh name='query' …` screenshots
  any set of configurations.

## Checks

```sh
cargo fmt --check
cargo test --locked
cargo check --locked --target wasm32-unknown-unknown
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown -- -D warnings
trunk build --release
scripts/smoke.sh
```

Native unit tests cover repeatable and connected generation across 100 seeds,
map boundaries and spawn protection, collision and wall sliding, movement speed
and heading, mesh winding and closed gallery shapes, procedural stages (seed
repeatability, bounds, winding, triangle budgets), stage switching, camera
bounds, WebGPU projection conventions, URL parameter parsing, and WGSL: every
shader must parse and validate, every uniform struct must match its WGSL counterpart's size and field offsets, the
shading-mode and view constants must match their Rust enums, and the default
line style must draw plain lines.
The WASM checks compile the actual application; native checks alone do not.

`scripts/smoke.sh` builds, serves `dist/` on a free local port, and loads the
app in headless Chrome with WebGPU for each case (default: one per mode and
debug view, plus styled lines, the gallery, and the procedural stages). It waits
for rendered frames, fails on startup messages or console errors, and saves
screenshots to `target/smoke/`. This catches WGSL that naga accepts but Chrome's compiler
rejects. Pass `name='query'` arguments for other configurations,
`--no-build` to reuse `dist/`, and set `CHROME` if Chrome is not in
`/Applications`. It runs where Chrome and the GPU are (the Mac), and needs
Python 3, curl, and Node.js 22+ (no npm packages).

On the target Mac, verify generation and seed repeatability, painting all three
brushes (including fast drags), immediate geometry updates, and the fixed outer
wall/spawn protection. Enter Walk and check movement, looking, corner collision,
wall sliding, Esc, and resetting to spawn. Check that typing a seed does not move
the player and that switching tabs clears held movement. Also verify orbit/zoom,
lighting controls, UI input capture, resize, Retina scaling (including display
changes), and a rebuild/refresh through the SSH tunnel. Switch stages and check
that the gallery and the procedural stages orbit around their scenes, that walking
is unavailable there, that Next seed changes each procedural stage, and
that returning to the dungeon keeps its edits.
Open DevTools and check for GPU errors.
Also verify a WebGPU-disabled browser shows a useful message instead of a blank
page. The presence of Chrome alone does not guarantee an available GPU adapter;
check hardware acceleration and `chrome://gpu` if startup fails.

## Deployment

`.github/workflows/ci.yml` runs the checks above, except `scripts/smoke.sh`,
on every pull request and push to `main`, then runs
`trunk build --release --public-url /explore-rast/`. Pushes to `main` publish
`dist/` to GitHub Pages at https://nitesh201.github.io/explore-rast/, which is
HTTPS, so WebGPU works there without the SSH tunnel. Query parameters and
**Link to this setup** work on that URL too. A deploy takes a few minutes, so
keep the local build and tunnel for day-to-day iteration. The CI runners have
no GPU: run `scripts/smoke.sh` on the Mac before merging shader changes.

One-time repository setting: **Settings → Pages → Source: GitHub Actions**.

## Boundaries

The initial target is WebGPU in Chrome on macOS / Apple M2 Max. No optional GPU
features are requested. Native hosting, WebGL fallback, external assets, shadows,
compute demonstrations, shader live reload, docking, and GPU profiling are
deferred. Settings persist only through URL parameters; saved settings and
presets are not implemented. The code stays in one crate with concrete types; extract
reusable engine interfaces when experiments establish what they need to be.
