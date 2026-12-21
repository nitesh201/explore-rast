//! Everything that talks to the GPU. wgpu is a wasm32-only dependency, so only
//! `uniforms` (plain data, tested natively) is built for the host.
pub mod uniforms;

#[cfg(target_arch = "wasm32")]
mod post;
#[cfg(target_arch = "wasm32")]
mod renderer;
#[cfg(target_arch = "wasm32")]
mod scene_pass;

#[cfg(target_arch = "wasm32")]
pub use renderer::Renderer;
