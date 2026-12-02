//! What a 2D frame draws, and the backends that draw it.
//!
//! A painter sends a frame's items to a [`Sink`]. Each backend implements
//! it in its own form: [`vello::Recorder`] (feature `vello`) writes straight
//! into a `vello::Scene`, [`cpu::Renderer`] (feature `cpu`) draws into a
//! pixel buffer with no GPU, and [`DisplayList`] records the frame for
//! backends that need all of it before drawing, and replays it into any
//! sink. Shapes and transforms are kurbo's `f64` types, passed on exactly
//! as given. See `docs/render.md` for the design.
//!
//! # Examples
//!
//! ```
//! use kurbo::{Affine, Rect, Stroke};
//! use peniko::Color;
//! use scenery_render::{DisplayList, Paint, Sink, StrokePaint};
//!
//! let outline = Stroke::new(2.0);
//! let mut list = DisplayList::new();
//! list.rect(
//!     Affine::IDENTITY,
//!     Rect::new(0.0, 0.0, 40.0, 20.0).to_rounded_rect(4.0),
//!     Paint {
//!         fill: Some(Color::BLACK),
//!         stroke: Some(StrokePaint {
//!             style: &outline,
//!             color: Color::WHITE,
//!         }),
//!     },
//! );
//! assert_eq!(list.len(), 1);
//! ```
#![warn(missing_docs)]

#[cfg(feature = "cpu")]
pub mod cpu;
mod display_list;
#[cfg(feature = "gpu")]
mod gpu;
mod sink;
#[cfg(test)]
mod test_frame;
#[cfg(feature = "vello")]
pub mod vello;

pub use display_list::DisplayList;
pub use sink::{Glyph, GlyphRun, Paint, Sink, StrokePaint};
