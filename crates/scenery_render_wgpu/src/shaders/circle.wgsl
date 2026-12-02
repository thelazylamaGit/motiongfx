// A circle. Geometry: `[cx, cy, r, 0]`.

fn quad_circle(s: Shape) -> Quad {
    let reach = s.geometry.z + s.stroke_width * 0.5;
    return Quad(s.geometry.xy - vec2(reach), vec2(2.0 * reach, 0.0), vec2(0.0, 2.0 * reach));
}

fn coverage_circle(p: vec2<f32>, s: Shape, f: Footprint) -> Coverage {
    let offset = p - s.geometry.xy;
    let d = length(offset) - s.geometry.z;
    let n = unit_or(offset, vec2(1.0, 0.0));
    let half_stroke = s.stroke_width * 0.5;
    // The ring between the outline offset outwards and inwards.
    return Coverage(edge(d, n, f), edge(d - half_stroke, n, f) - edge(d + half_stroke, n, f));
}
