//! `scenery_2d` paints exactly what this crate paints for the same
//! objects: the same items, with bit-identical numbers (compared through
//! `Debug`, which prints every `f64` exactly). It guards the move of the
//! examples onto `scenery_2d` (phase 9 of `docs/scenery-plan.md`), whose
//! frame fingerprints must not change.

use motiongfx_2d::{
    Animation, Circle, Color, Painter, Rectangle, Scene, Size, View,
};
use scenery_render::DisplayList;

const VIEW: View = View {
    viewport: Size::new(1280.0, 720.0),
    canvas: Size::new(1920.0, 1080.0),
    scale_factor: 1.5,
};

const NEW_VIEW: scenery_2d::View = scenery_2d::View {
    viewport: VIEW.viewport,
    canvas: VIEW.canvas,
    scale_factor: VIEW.scale_factor,
};

fn spot(index: usize) -> (f64, f64) {
    let x = (index * 37 % 1900) as f64 - 950.0;
    let y = (index * 53 % 1060) as f64 - 530.0;
    (x, y)
}

fn hue(index: usize) -> Color {
    let t = (index % 64) as f32 / 64.0;
    Color::new([0.3 + 0.7 * t, 0.9 - 0.6 * t, 0.5, 0.8])
}

/// What each object looks like, for both worlds to build.
fn rectangle(index: usize) -> (f64, f64, Color, Option<f64>, f64) {
    let stroke = index.is_multiple_of(4).then_some(1.5);
    let radius = if index.is_multiple_of(3) { 2.0 } else { 0.0 };
    (8.0, 4.0 + (index % 20) as f64, hue(index), stroke, radius)
}

fn transform(index: usize) -> ((f64, f64), f64, f64) {
    let scale = 1.0 + (index % 5) as f64 * 0.25;
    let rotation = (index % 7) as f64 * 0.3;
    (spot(index), scale, rotation)
}

fn old_frame(count: usize) -> String {
    let mut scene = Scene::new();
    for index in 0..count {
        let (position, scale, rotation) = transform(index);
        if index % 2 == 0 {
            let (w, h, fill, stroke, radius) = rectangle(index);
            let mut bar = Rectangle::new(w, h)
                .fill(fill)
                .radius(radius)
                .position(position)
                .scale(scale)
                .rotation(rotation)
                .opacity(0.9);
            if let Some(width) = stroke {
                bar = bar.stroke(Color::WHITE, width);
            }
            let parent = scene.add(bar);
            // A circle hanging off every tenth rectangle.
            if index % 10 == 0 {
                scene.add(
                    Circle::new(2.0)
                        .fill(hue(index + 1))
                        .stroke(Color::BLACK, 0.5)
                        .position((3.0, 1.0))
                        .scale(1.2)
                        .relative_to(parent),
                );
            }
        } else {
            scene.add(
                Circle::new(3.0)
                    .fill(hue(index))
                    .position(position)
                    .scale(scale)
                    .rotation(rotation),
            );
        }
    }
    let mut animation = scene.compile(Vec::<Animation>::new());
    animation.sample(std::time::Duration::ZERO);
    let mut list = DisplayList::new();
    Painter::default().paint(&animation, VIEW, &mut list);
    format!("{:?}", list.items().collect::<Vec<_>>())
}

fn new_frame(count: usize) -> String {
    use scenery_2d::{Transform, World};
    let mut world = World::new();
    for index in 0..count {
        let (position, scale, rotation) = transform(index);
        let placed = Transform {
            position: position.into(),
            scale,
            rotation,
        };
        if index % 2 == 0 {
            let (w, h, fill, stroke, radius) = rectangle(index);
            let mut bar = scenery_2d::Rectangle::new(w, h)
                .fill(fill)
                .radius(radius);
            if let Some(width) = stroke {
                bar = bar.stroke(Color::WHITE, width);
            }
            let parent = world.add(bar);
            *world.transform_mut(parent).unwrap() = placed;
            *world.opacity_mut(parent).unwrap() = 0.9;
            if index % 10 == 0 {
                let dot = world.add_to(
                    parent,
                    scenery_2d::Circle::new(2.0)
                        .fill(hue(index + 1))
                        .stroke(Color::BLACK, 0.5),
                );
                *world.transform_mut(dot).unwrap() = Transform {
                    position: (3.0, 1.0).into(),
                    scale: 1.2,
                    rotation: 0.0,
                };
                // `relative_to` doesn't pass opacity on; a child in a
                // world does, so undo the parent's here.
                *world.opacity_mut(dot).unwrap() = 1.0 / 0.9;
            }
        } else {
            let dot = world
                .add(scenery_2d::Circle::new(3.0).fill(hue(index)));
            *world.transform_mut(dot).unwrap() = placed;
        }
    }
    world.update();
    let mut list = DisplayList::new();
    scenery_2d::Painter::default().paint(&world, NEW_VIEW, &mut list);
    format!("{:?}", list.items().collect::<Vec<_>>())
}

#[test]
fn scenery_2d_paints_the_same_items_bit_for_bit() {
    let old = old_frame(200);
    let new = new_frame(200);
    assert!(old.len() > 1000, "the frame has content");
    if old != new {
        let at = old
            .bytes()
            .zip(new.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(old.len().min(new.len()));
        let from = at.saturating_sub(200);
        panic!(
            "frames differ at byte {at}:\n old: …{}\n new: …{}",
            &old[from..(at + 200).min(old.len())],
            &new[from..(at + 200).min(new.len())],
        );
    }
}
