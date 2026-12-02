//! Shared headless check for examples: the animation compiles (building it
//! panics otherwise), samples at any time including backwards, and renders
//! a frame, without opening a window.
//!
//! With `MGFX_FINGERPRINTS=<dir>` set, it also samples many more times and
//! writes a fingerprint of each frame's encoding to `<dir>/<example>.txt`,
//! so a change to the renderer can be checked to draw the same frames.
use motiongfx_2d::CompiledScene;
use motiongfx_2d::Painter;
use motiongfx_2d::Size;
use motiongfx_2d::View;
use scenery_render::vello::Recorder;
use std::time::Duration;

#[path = "fingerprint.rs"]
mod fingerprint;

pub fn check(mut animation: CompiledScene) {
    let end = animation.duration();
    let size = Size::new(1280.0, 720.0);
    let mut painter = Painter::default();
    let view = View {
        viewport: size,
        canvas: size,
        scale_factor: 1.0,
    };
    let mut scene = vello::Scene::new();
    let Some(dir) = std::env::var_os("MGFX_FINGERPRINTS") else {
        for time in
            [Duration::ZERO, end / 2, end, end / 3, Duration::ZERO]
        {
            animation.sample(time);
            scene.reset();
            painter.paint(
                &animation,
                view,
                &mut Recorder::new(&mut scene),
            );
        }
        return;
    };
    // Forwards in even steps, then jumps back and forth.
    let forwards = (0..=48).map(|step| end * step / 48);
    let jumps = [7, 31, 2, 45, 19, 0, 38, 11, 48, 23]
        .map(|step| end * step / 48);
    let mut lines = String::new();
    for time in forwards.chain(jumps) {
        animation.sample(time);
        scene.reset();
        painter.paint(
            &animation,
            view,
            &mut Recorder::new(&mut scene),
        );
        lines += &format!(
            "{} {:016x}\n",
            time.as_nanos(),
            fingerprint::of(&scene)
        );
    }
    let exe =
        std::env::current_exe().expect("the test knows its path");
    let stem = exe.file_stem().unwrap().to_string_lossy();
    let name = stem.split('-').next().unwrap();
    std::fs::write(
        std::path::Path::new(&dir).join(format!("{name}.txt")),
        lines,
    )
    .expect("the fingerprint directory is writable");
}
