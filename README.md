# explore-rast

A small Rust/wgpu rendering testbed that runs in the browser through WebAssembly.
It owns GPU initialization and frame submission, with egui overlaid for debugging.
The starting scene is a lit cube and ground plane with an orbit camera.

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

## Controls

- Left-drag outside the debug panel to orbit; scroll or use the trackpad to zoom.
- Use **Reset camera** to restore the initial view.
- Change the cube color, direction toward the light, intensity, background, and
  cube rotation in the debug panel. Colors are linear RGB; output uses an sRGB view.
- Frame interval and FPS are smoothed browser frame timings, **not GPU timings**.
  Adapter information may be limited by browser privacy settings.

The canvas follows the viewport and device pixel ratio, including Retina screens.
Resolution is bounded by the GPU's maximum texture size. UI interactions are
consumed before camera input.

## Code map

| Module | Responsibility / first place to edit |
| --- | --- |
| `src/main.rs` | Browser entry point and panic reporting |
| `src/app.rs` | Canvas/window lifecycle, async startup, input, redraw scheduling |
| `src/renderer.rs` | GPU resources, uniform uploads, scene/UI passes, submission |
| `src/scene.rs` | Procedural geometry, orbit camera, settings, animation |
| `src/scene.wgsl` | Vertex transforms and ambient/directional diffuse lighting |
| `src/ui.rs` | Debug controls and browser frame statistics |
| `index.html` | Canvas, loading/error message, minimal browser shell |

For each frame, the app forwards input to egui first. The renderer acquires the
canvas texture, builds the debug UI, updates the scene and uniforms, draws the
scene with depth testing, draws egui, submits the encoder, and presents.
Recoverable surface problems recreate/reconfigure the surface; fatal GPU errors
stop drawing and show a message with a reload instruction.

The world is right-handed with Y up and WebGPU depth in 0..1. Cube faces have
separate vertices for flat normals. CPU uniform layouts explicitly match WGSL.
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

Native unit tests exercise camera bounds and WebGPU projection conventions.
The WASM checks compile the actual application; native checks alone do not.

On the target Mac, verify the lit scene, camera orbit/zoom/reset, live controls,
UI input capture, resize, Retina scaling (including display changes), and a
rebuild/refresh through the SSH tunnel. Open DevTools and check for GPU errors.
Also verify a WebGPU-disabled browser shows a useful message instead of a blank
page. The presence of Chrome alone does not guarantee an available GPU adapter;
check hardware acceleration and `chrome://gpu` if startup fails.

## Boundaries

The initial target is WebGPU in Chrome on macOS / Apple M2 Max. No optional GPU
features are requested. Native hosting, WebGL fallback, external assets, shadows,
compute demonstrations, shader live reload, saved settings, docking, and GPU
profiling are deferred. The code stays in one crate with concrete types; extract
reusable engine interfaces when experiments establish what they need to be.
