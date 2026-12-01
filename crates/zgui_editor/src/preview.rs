//! The scene preview: a zgui surface the sampled animation is drawn into
//! with the Vello renderer zgui already keeps for its device.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use scenery_render::DisplayList;
use vello::Scene;
use vello::kurbo::Size;
use zgui::surface::{SurfaceRenderCx, SurfaceRenderer, wgpu};

/// Draws the animation at the time the editor asks for. zgui calls it on
/// the first frame, after a resize, and each time the clock invalidates the
/// surface.
pub(crate) struct Preview {
    animation: motiongfx_2d::CompiledScene,
    painter: motiongfx_2d::Painter,
    /// The display list each frame is painted into, kept for its
    /// allocations.
    frame: DisplayList,
    canvas: Size,
    /// The time to show, written by the editor's clock and controls.
    wanted: Rc<Cell<Duration>>,
    scene: Scene,
    /// Whether a failure to draw has been reported, so a device that can't
    /// run Vello says so once rather than every frame.
    reported: bool,
}

impl Preview {
    pub(crate) fn new(
        animation: motiongfx_2d::CompiledScene,
        painter: motiongfx_2d::Painter,
        canvas: Size,
        wanted: Rc<Cell<Duration>>,
    ) -> Self {
        Self {
            animation,
            painter,
            frame: DisplayList::new(),
            canvas,
            wanted,
            scene: Scene::new(),
            reported: false,
        }
    }
}

impl SurfaceRenderer for Preview {
    fn render(&mut self, cx: &mut SurfaceRenderCx<'_>) {
        let scale = f64::from(cx.scale);
        let viewport = Size::new(
            f64::from(cx.size.width) / scale,
            f64::from(cx.size.height) / scale,
        );
        self.scene.reset();
        self.animation.sample(self.wanted.get());
        self.painter.paint(
            &self.animation,
            &mut self.frame,
            viewport,
            self.canvas,
            scale,
        );
        scenery_render::vello::encode(&self.frame, &mut self.scene);
        if let Err(error) =
            cx.render_vello(&self.scene, *self.animation.background())
            && !std::mem::replace(&mut self.reported, true)
        {
            eprintln!("the preview can't be drawn: {error}");
        }
    }

    fn usage(&self) -> wgpu::TextureUsages {
        // Vello's compute pass writes the texture directly.
        wgpu::TextureUsages::STORAGE_BINDING
    }
}
