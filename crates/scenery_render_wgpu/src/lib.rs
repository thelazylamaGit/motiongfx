//! Draws a `scenery_render::DisplayList` with an instanced wgpu pipeline for
//! simple shapes, and Vello for the rest.
//!
//! A frame goes display list → a plan (runs of shapes and of
//! Vello content, on the CPU) → upload → passes. See `docs/render.md`.
#![warn(missing_docs)]
// The renderer that drives the plan arrives with the GPU side (7b step 2b).
#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the GPU renderer arrives in step 2b"
    )
)]

mod instance;
mod plan;
