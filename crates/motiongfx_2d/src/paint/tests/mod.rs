//! Tests of painting, and of authoring behaviour observed through what is
//! painted. They compare Vello encodings, so the display list is encoded
//! through `scenery_render`'s Vello backend as hosts do.

use std::ops::{Deref, DerefMut};

pub(super) use super::path_cache::PathGeometry;
pub(super) use crate::*;
pub(super) use motiongfx::prelude::{
    Registry, TrackOrdering, ease, ms, path, s,
};
pub(super) use std::time::Duration;
pub(super) use vello::kurbo::Stroke;
pub(super) use vello::peniko::Fill;

use super::Painter;
use scenery_render::DisplayList;

/// A painter that encodes each frame straight into a `vello::Scene`, as
/// the hosts do. Derefs to the [`Painter`] to reach its caches.
#[derive(Default)]
pub(super) struct Renderer {
    painter: Painter,
    list: DisplayList,
}

impl Renderer {
    pub(super) fn render<M: Model2d>(
        &mut self,
        animation: &motiongfx_authoring::CompiledScene<M>,
        scene: &mut vello::Scene,
        viewport: Size,
        canvas: Size,
        dpi: f64,
    ) {
        self.painter.paint(
            animation,
            &mut self.list,
            viewport,
            canvas,
            dpi,
        );
        scenery_render::vello::encode(&self.list, scene);
    }
}

impl Deref for Renderer {
    type Target = Painter;
    fn deref(&self) -> &Painter {
        &self.painter
    }
}

impl DerefMut for Renderer {
    fn deref_mut(&mut self) -> &mut Painter {
        &mut self.painter
    }
}

/// Paints one object into a fresh display list and encodes it into
/// `scene`, for tests that check how a single object is drawn.
fn encode_one(
    scene: &mut vello::Scene,
    paint: impl FnOnce(&mut DisplayList),
) {
    let mut list = DisplayList::new();
    paint(&mut list);
    scenery_render::vello::encode(&list, scene);
}

impl PathGeometry {
    pub(super) fn render(
        &mut self,
        path: &Path,
        scene: &mut vello::Scene,
        screen: Affine,
    ) {
        encode_one(scene, |list| self.paint(path, list, screen));
    }
}

impl super::text_cache::TextLayout {
    pub(super) fn render(
        &mut self,
        text: &Text,
        scene: &mut vello::Scene,
        screen: Affine,
        fonts: &mut Option<motiongfx_text::FontSystem>,
        selections: &[TextSelection],
    ) {
        encode_one(scene, |list| {
            self.paint(text, list, screen, fonts, selections)
        });
    }
}

/// Draws a circle on its own, as a line tip or scene object would be.
pub(super) trait RenderCircle {
    fn render(
        &self,
        scene: &mut vello::Scene,
        parent_transform: Affine,
        inherited_opacity: f32,
    );
}

impl RenderCircle for Circle {
    fn render(
        &self,
        scene: &mut vello::Scene,
        parent_transform: Affine,
        inherited_opacity: f32,
    ) {
        encode_one(scene, |list| {
            super::circle(
                list,
                self,
                parent_transform,
                inherited_opacity,
            )
        });
    }
}

mod bind_mut_tests;
mod binding_tests;
mod camera_tests;
mod canvas_tests;
mod line_tests;
mod scene_tests;
mod signal_tests;
mod style_tests;
mod text_tests;
