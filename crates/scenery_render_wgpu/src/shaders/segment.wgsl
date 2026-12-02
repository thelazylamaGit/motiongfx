// A stroked straight segment. Geometry: `[x0, y0, x1, y1]`. Only stroked:
// it has no fill.

// The segment's start, unit direction, unit normal and length.
struct SegmentFrame {
    start: vec2<f32>,
    along: vec2<f32>,
    across: vec2<f32>,
    length: f32,
}

fn segment_frame(s: Shape) -> SegmentFrame {
    let delta = s.geometry.zw - s.geometry.xy;
    let length = length(delta);
    let along = select(vec2(1.0, 0.0), delta / length, length > 0.0);
    return SegmentFrame(s.geometry.xy, along, vec2(-along.y, along.x), length);
}

// How far a cap reaches past the segment's end.
fn cap_reach(s: Shape) -> f32 {
    return select(s.stroke_width * 0.5, 0.0, s.ends == ENDS_SHARP);
}

fn quad_segment(s: Shape) -> Quad {
    let f = segment_frame(s);
    let half_width = s.stroke_width * 0.5;
    let reach = cap_reach(s);
    let origin = f.start - f.along * reach - f.across * half_width;
    return Quad(origin, f.along * (f.length + 2.0 * reach), f.across * 2.0 * half_width);
}

fn coverage_segment(p: vec2<f32>, s: Shape, f: Footprint) -> Coverage {
    let frame = segment_frame(s);
    let half_width = s.stroke_width * 0.5;
    // The point relative to the segment's middle, in the segment's frame.
    let middle = frame.start + frame.along * frame.length * 0.5;
    let local = p - middle;
    let along = dot(local, frame.along);
    let beyond = abs(along) - frame.length * 0.5;
    var stroke: f32;
    if s.ends == ENDS_ROUND && beyond > 0.0 {
        // In a round cap: the distance to the segment's end.
        let across = dot(local, frame.across);
        let n = unit_or(frame.along * beyond + frame.across * across, frame.along);
        stroke = edge(length(vec2(beyond, across)) - half_width, n, f);
    } else if s.ends == ENDS_ROUND {
        // Along the body: a band across the segment, exact at any width.
        stroke = slab(dot(local, frame.across), half_width, units_along(f, frame.across));
    } else {
        // Butt or square caps: a box along the segment.
        let half = vec2(frame.length * 0.5 + cap_reach(s), half_width);
        stroke = box_coverage(local, half, f, frame.along, frame.across);
    }
    return Coverage(0.0, stroke);
}
