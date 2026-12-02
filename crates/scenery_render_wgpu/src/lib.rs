//! Draws a `scenery_render::DisplayList` with an instanced wgpu pipeline for
//! simple shapes, and Vello for the rest.
//!
//! Each frame is planned on the CPU into runs, in paint order: rectangles,
//! circles and segments the shape pipeline can draw exactly become 60-byte
//! instances, one instanced draw per run; everything else is drawn by a
//! Vello renderer the caller lends, straight into the target when nothing
//! lies under it and otherwise into a scratch texture composited at its
//! place. See `docs/render.md`.
//!
//! # Examples
//!
//! ```no_run
//! # fn draw(
//! #     device: &vello::wgpu::Device,
//! #     queue: &vello::wgpu::Queue,
//! #     vello: &mut vello::Renderer,
//! #     view: &vello::wgpu::TextureView,
//! #     list: &scenery_render::DisplayList,
//! # ) -> Result<(), scenery_render_wgpu::Error> {
//! use peniko::Color;
//! use scenery_render_wgpu::{Frame, Renderer, Target};
//!
//! let mut renderer = Renderer::new(device);
//! renderer.render(
//!     device,
//!     queue,
//!     vello,
//!     Frame {
//!         list,
//!         background: Color::BLACK,
//!         overlay: None,
//!     },
//!     Target {
//!         view,
//!         width: 1280,
//!         height: 720,
//!     },
//! )?;
//! # Ok(())
//! # }
//! ```
#![warn(missing_docs)]

mod bounds;
mod instance;
mod kind;
mod layers;
mod pipeline;
mod plan;
mod renderer;

pub use pipeline::TARGET_FORMAT;
pub use renderer::{Error, Frame, Renderer, Target};
