//! Texts as glyph runs: the outline behind the fill, each glyph painted
//! with the colour, opacity and transform of the selections covering it.

use kurbo::{Affine, Join, Stroke, Vec2};
use scenery_render::{
    Glyph, GlyphRun, GlyphStyle, GlyphTransform, Sink,
};
use scenery_text::TextAlign;

use crate::{Text, Transform};

/// A text's frame: `base` then its node's transform, multiplied step by
/// step as `motiongfx_2d` does, so frames match to the last bit.
fn frame(base: Affine, local: &Transform) -> Affine {
    base * Affine::translate((local.position.x, -local.position.y))
        * Affine::rotate(-local.rotation)
        * Affine::scale(local.scale)
}

/// How far left of the node's position the block starts.
fn anchor(align: TextAlign, width: f64) -> f64 {
    match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => width / 2.0,
        TextAlign::Right => width,
    }
}

/// Which of a text's two glyph runs is being painted.
#[derive(Clone, Copy)]
enum Layer {
    /// The outline, behind the fill, in the text's stroke colour.
    Outline,
    /// The letters, in the fill colour of the latest selection covering
    /// each.
    Fill,
}

pub(super) fn text(
    sink: &mut impl Sink,
    text: &Text,
    base: Affine,
    local: &Transform,
    opacity: f64,
) {
    if local.scale == 0.0 || opacity <= 0.0 {
        return;
    }
    let Some(layout) = text.prepared() else {
        return;
    };
    let transform = frame(base, local)
        * Affine::translate((
            -anchor(text.layout.align, layout.size.width),
            0.0,
        ));
    let opacity = opacity.clamp(0.0, 1.0);
    let outline = (text.stroke_width > 0.0
        && text.stroke.components[3] > 0.0)
        .then(|| {
            Stroke::new(text.stroke_width).with_join(Join::Round)
        });
    let mut first = 0;
    for run in &layout.runs {
        let run_with = |style| GlyphRun {
            transform,
            font: &run.font,
            font_size: run.font_size,
            normalized_coords: &run.normalized_coords,
            style,
        };
        if let Some(outline) = &outline {
            layer(
                sink,
                run_with(GlyphStyle::Stroke(outline)),
                text,
                (first, &run.glyphs),
                Layer::Outline,
                opacity,
            );
        }
        layer(
            sink,
            run_with(GlyphStyle::Fill),
            text,
            (first, &run.glyphs),
            Layer::Fill,
            opacity,
        );
        first += run.glyphs.len();
    }
}

/// Sends `glyphs`, the first of them glyph `first` of `text`, as `run`
/// painted for `layer`, unless every one is invisible.
fn layer(
    sink: &mut impl Sink,
    run: GlyphRun<'_>,
    text: &Text,
    (first, glyphs): (usize, &[scenery_text::Glyph]),
    layer: Layer,
    opacity: f64,
) {
    let painted =
        glyphs.iter().enumerate().filter_map(|(index, glyph)| {
            painted_glyph(text, first + index, glyph, layer, opacity)
        });
    if painted.clone().next().is_some() {
        sink.glyphs(run, painted);
    }
}

/// Glyph `index` of `text` (counted across runs) as `layer` paints it,
/// or `None` if it is invisible.
fn painted_glyph(
    text: &Text,
    index: usize,
    glyph: &scenery_text::Glyph,
    layer: Layer,
    opacity: f64,
) -> Option<Glyph> {
    let covering = text.covering(index);
    let color = match (layer, covering.iter().max()) {
        (Layer::Outline, _) => text.stroke,
        (Layer::Fill, Some(&latest)) => {
            text.selection_at(latest).0.fill
        }
        (Layer::Fill, None) => text.fill,
    };
    let selected: f64 = covering
        .iter()
        .map(|&at| text.selection_at(at).0.opacity.clamp(0.0, 1.0))
        .product();
    let alpha = color.components[3] * (opacity * selected) as f32;
    if alpha <= 0.0 {
        return None;
    }
    let mut painted = Glyph::new(
        glyph.id,
        glyph.x,
        glyph.y,
        color.with_alpha(alpha),
    );
    // The shortest selection moves first, then each longer one around it.
    let mut moved = None;
    for &at in covering.iter().rev() {
        let (selection, centre) = text.selection_at(at);
        let (Some(centre), true) =
            (centre, selection.transform != Transform::IDENTITY)
        else {
            continue;
        };
        let (position, linear) = moved.get_or_insert((
            kurbo::Point::new(glyph.x.into(), glyph.y.into()),
            Affine::IDENTITY,
        ));
        let turn = Affine::rotate(-selection.transform.rotation)
            * Affine::scale(selection.transform.scale);
        let moved_to = centre.to_vec2()
            + Vec2::new(
                selection.transform.position.x,
                -selection.transform.position.y,
            );
        *position = (Affine::translate(moved_to)
            * turn
            * Affine::translate(-centre.to_vec2()))
            * *position;
        *linear = turn * *linear;
    }
    if let Some((position, linear)) = moved {
        painted.x = position.x as f32;
        painted.y = position.y as f32;
        painted.transform = GlyphTransform::from_affine(linear);
    }
    Some(painted)
}
