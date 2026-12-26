//! The outline of an icon's drawing, so an arrow can end on the ink instead of on the
//! icon's square (docs section 419).

use crate::{IconStyle, icon_document, split_svg};
use quick_xml::events::{BytesStart, Event};

type Point = (f64, f64);

/// What an element inherits from the groups around it.
#[derive(Clone)]
struct Paint {
    /// Affine `[a b c d e f]`, to the icon's box.
    to_box: [f64; 6],
    fill: bool,
    stroke: bool,
    stroke_width: f64,
    opacity: f64,
}

/// Every line of the outline of `key`'s drawing (curves in short chords), in its box:
/// `(0, 0)` is the top left corner and `(1, 1)` the bottom right. Lines inside the drawing
/// are among them. What is nearly transparent is left out, and so are `<use>` copies; clip
/// paths are not applied. Empty when there is no such icon.
pub fn icon_outline(key: &str, style: IconStyle) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    for (paint, lines) in ink(key, style) {
        for line in lines {
            if paint.fill {
                out.extend(line.iter().copied().zip(line.iter().copied().cycle().skip(1)));
            }
            if paint.stroke {
                let [a, b, c, d, ..] = paint.to_box;
                let half = paint.stroke_width * (a * d - b * c).abs().sqrt() / 2.0;
                out.extend(line.windows(2).flat_map(|s| stroke_box(s[0], s[1], half)));
            }
        }
    }
    out
}

/// How far in from its box the solid square a logo is drawn on starts, as a share of the
/// box; `None` for a logo with a shape of its own (docs section 435). The square is one
/// filled shape with a corner within 2 % of each corner of the box, and is no mere frame.
pub fn square_inset(key: &str, style: IconStyle) -> Option<f64> {
    let area = |l: &[Point]| (l.iter().zip(l.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>() / 2.0).abs();
    ink(key, style).iter().filter(|(paint, _)| paint.fill).find_map(|(_, lines)| {
        lines.iter().find_map(|line| {
            let inset = line.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
            let near = |a: f64, b: f64| (a - b).abs() < 0.002;
            let edge = |v: f64| near(v, inset) || near(v, 1.0 - inset);
            let square = inset.abs() < 0.02
                && line.iter().all(|p| edge(p.0) || edge(p.1))
                && [(inset, inset), (1.0 - inset, inset), (inset, 1.0 - inset), (1.0 - inset, 1.0 - inset)].iter().all(|c| line.iter().any(|p| near(p.0, c.0) && near(p.1, c.1)));
            // What the shape's other subpaths can cut out of it.
            let holes = lines.iter().map(|l| area(l)).sum::<f64>() - area(line);
            (square && holes < area(line) / 2.0).then_some(inset)
        })
    })
}

/// [`icon_document`] for a logo that stands on its own, as big as a tile: one drawn on a
/// solid square gets a tile's round corners, of radius `corner` (a share of the box).
pub fn logo_document(key: &str, style: IconStyle, corner: f64) -> Option<String> {
    let doc = icon_document(key, style)?;
    let Some(inset) = square_inset(key, style) else { return Some(doc) };
    let (vb, inner) = split_svg(&doc);
    let [x, y, side, _] = numbers(&vb)[..] else { return Some(doc) };
    let (x, y, w, r) = (x + inset * side, y + inset * side, side * (1.0 - 2.0 * inset), corner * side);
    let open = &doc[..doc.find('>')? + 1];
    Some(format!(r##"{open}<clipPath id="corners"><rect x="{x:.3}" y="{y:.3}" width="{w:.3}" height="{w:.3}" rx="{r:.3}"/></clipPath><g clip-path="url(#corners)">{inner}</g></svg>"##))
}

/// Every painted shape of `key`'s drawing: its paint, and its lines in the icon's box.
fn ink(key: &str, style: IconStyle) -> Vec<(Paint, Vec<Vec<Point>>)> {
    let Some(doc) = icon_document(key, style) else { return Vec::new() };
    let mut out = Vec::new();
    let mut open = vec![Paint { to_box: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], fill: true, stroke: false, stroke_width: 1.0, opacity: 1.0 }];
    let mut reader = quick_xml::Reader::from_str(&doc);
    // Depth inside an element that is only a definition.
    let mut hidden = 0;
    // A document that does not parse ends the outline where it breaks.
    while let Ok(event) = reader.read_event() {
        let (e, empty) = match &event {
            Event::Start(e) => (e, false),
            Event::Empty(e) => (e, true),
            Event::End(_) => {
                hidden = (hidden - 1).max(0);
                open.pop();
                continue;
            }
            Event::Eof => break,
            _ => continue,
        };
        let Some(outer) = open.last() else { break };
        let paint = inherit(outer, e);
        let definition = matches!(e.local_name().as_ref(), b"defs" | b"clipPath" | b"mask" | b"symbol" | b"pattern" | b"marker");
        if hidden == 0 && !definition && paint.opacity > 0.25 && (paint.fill || paint.stroke) {
            let lines = shape_lines(e).into_iter().map(|line| line.into_iter().map(|p| apply(&paint.to_box, p)).collect()).collect();
            out.push((paint.clone(), lines));
        }
        if !empty {
            hidden += i32::from(hidden > 0 || definition);
            open.push(paint);
        }
    }
    out
}

/// The four sides of a stroked line: its box, half the stroke's width past each end.
fn stroke_box(a: Point, b: Point, half: f64) -> [(Point, Point); 4] {
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
    let (ux, uy) = ((b.0 - a.0) / len * half, (b.1 - a.1) / len * half);
    let c = [(a.0 - ux - uy, a.1 - uy + ux), (b.0 + ux - uy, b.1 + uy + ux), (b.0 + ux + uy, b.1 + uy - ux), (a.0 - ux + uy, a.1 - uy - ux)];
    [(c[0], c[1]), (c[1], c[2]), (c[2], c[3]), (c[3], c[0])]
}

/// An attribute's value, a `style` property of the same name first.
fn attr(e: &BytesStart, name: &str) -> Option<String> {
    let raw = |n: &str| e.try_get_attribute(n).ok().flatten().and_then(|a| a.unescape_value().ok()).map(|v| v.trim().to_string());
    let styled = raw("style").and_then(|s| s.split(';').filter_map(|p| p.split_once(':')).find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_string()));
    styled.or_else(|| raw(name))
}

fn number(e: &BytesStart, name: &str) -> Option<f64> {
    attr(e, name)?.trim_end_matches("px").parse().ok()
}

fn inherit(outer: &Paint, e: &BytesStart) -> Paint {
    let mut p = outer.clone();
    if e.local_name().as_ref() == b"svg" {
        // Fitted into the box and centred, as `preserveAspectRatio="xMidYMid meet"` does.
        if let [x, y, w, h] = numbers(&attr(e, "viewBox").unwrap_or_default())[..] {
            let s = 1.0 / w.max(h).max(1e-9);
            p.to_box = [s, 0.0, 0.0, s, 0.5 - (x + w / 2.0) * s, 0.5 - (y + h / 2.0) * s];
        }
    }
    for step in attr(e, "transform").unwrap_or_default().split(')') {
        let Some((name, args)) = step.split_once('(') else { continue };
        let n = numbers(args);
        let at = |i: usize| n.get(i).copied();
        let m = match name.trim_matches([' ', ',']) {
            "translate" => [1.0, 0.0, 0.0, 1.0, at(0).unwrap_or(0.0), at(1).unwrap_or(0.0)],
            "scale" => [at(0).unwrap_or(1.0), 0.0, 0.0, at(1).or(at(0)).unwrap_or(1.0), 0.0, 0.0],
            "rotate" => {
                let (sin, cos) = at(0).unwrap_or(0.0).to_radians().sin_cos();
                let (x, y) = (at(1).unwrap_or(0.0), at(2).unwrap_or(0.0));
                [cos, sin, -sin, cos, x - cos * x + sin * y, y - sin * x - cos * y]
            }
            "matrix" => n[..].try_into().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            _ => continue,
        };
        let o = p.to_box;
        let (x, y) = apply(&o, (m[4], m[5]));
        p.to_box = [o[0] * m[0] + o[2] * m[1], o[1] * m[0] + o[3] * m[1], o[0] * m[2] + o[2] * m[3], o[1] * m[2] + o[3] * m[3], x, y];
    }
    if let Some(v) = attr(e, "fill") {
        p.fill = v != "none";
    }
    if let Some(v) = attr(e, "stroke") {
        p.stroke = v != "none";
    }
    p.stroke_width = number(e, "stroke-width").unwrap_or(p.stroke_width);
    p.opacity *= number(e, "opacity").unwrap_or(1.0) * number(e, "fill-opacity").unwrap_or(1.0);
    p
}

fn apply(m: &[f64; 6], (x, y): Point) -> Point {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn numbers(s: &str) -> Vec<f64> {
    let mut rest = s;
    std::iter::from_fn(|| next_number(&mut rest)).collect()
}

/// Takes the next number off the front of `s`, whose separators may be left out (`1-2.5.5`).
fn next_number(s: &mut &str) -> Option<f64> {
    let t = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    let (mut dot, mut exp, mut end) = (false, false, 0);
    for (i, c) in t.bytes().enumerate() {
        let after_e = i > 0 && matches!(t.as_bytes()[i - 1], b'e' | b'E');
        match c {
            b'0'..=b'9' => {}
            b'+' | b'-' if i == 0 || after_e => {}
            b'.' if !dot && !exp => dot = true,
            b'e' | b'E' if !exp && i > 0 => exp = true,
            _ => break,
        }
        end = i + 1;
    }
    let v = t[..end].parse().ok()?;
    *s = &t[end..];
    Some(v)
}

/// A basic shape's outline as polylines, in its own coordinates.
fn shape_lines(e: &BytesStart) -> Vec<Vec<Point>> {
    let n = |name: &str| number(e, name).unwrap_or(0.0);
    let ellipse = |rx: f64, ry: f64| {
        let (cx, cy) = (n("cx"), n("cy"));
        vec![(0..=32).map(|i| (f64::from(i) * std::f64::consts::TAU / 32.0).sin_cos()).map(|(s, c)| (cx + rx * c, cy + ry * s)).collect()]
    };
    match e.local_name().as_ref() {
        b"path" => path_lines(&attr(e, "d").unwrap_or_default()),
        b"circle" => ellipse(n("r"), n("r")),
        b"ellipse" => ellipse(n("rx"), n("ry")),
        b"rect" => {
            let (x, y, w, h) = (n("x"), n("y"), n("width"), n("height"));
            let rx = number(e, "rx").or(number(e, "ry")).unwrap_or(0.0).min(w / 2.0);
            let ry = number(e, "ry").unwrap_or(rx).min(h / 2.0);
            path_lines(&format!(
                "M{} {y}h{}a{rx} {ry} 0 0 1 {rx} {ry}v{}a{rx} {ry} 0 0 1 -{rx} {ry}h-{}a{rx} {ry} 0 0 1 -{rx} -{ry}v-{}a{rx} {ry} 0 0 1 {rx} -{ry}z",
                x + rx, w - 2.0 * rx, h - 2.0 * ry, w - 2.0 * rx, h - 2.0 * ry
            ))
        }
        b"line" => vec![vec![(n("x1"), n("y1")), (n("x2"), n("y2"))]],
        b"polygon" | b"polyline" => {
            let mut line: Vec<Point> = numbers(&attr(e, "points").unwrap_or_default()).chunks_exact(2).map(|p| (p[0], p[1])).collect();
            if e.local_name().as_ref() == b"polygon" {
                line.extend(line.first().copied());
            }
            vec![line]
        }
        _ => Vec::new(),
    }
}

/// Path data as polylines, one per subpath; a curve becomes eight chords.
fn path_lines(d: &str) -> Vec<Vec<Point>> {
    const CHORDS: u32 = 8;
    let mut lines: Vec<Vec<Point>> = Vec::new();
    let (mut rest, mut cmd, mut start, mut at) = (d, 'M', (0.0, 0.0), (0.0, 0.0));
    // Whether no subpath is open.
    let mut closed = true;
    // The last curve's control point, for the smooth commands.
    let mut ctrl: Option<(char, Point)> = None;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        let Some(c) = rest.chars().next() else { return lines };
        if c.is_ascii_alphabetic() {
            cmd = c;
            rest = &rest[1..];
        } else if cmd.eq_ignore_ascii_case(&'Z') {
            return lines;
        }
        let kind = cmd.to_ascii_uppercase();
        let base = if cmd.is_ascii_lowercase() { at } else { (0.0, 0.0) };
        if kind == 'Z' {
            lines.last_mut().into_iter().for_each(|l| l.push(start));
            (at, ctrl, closed) = (start, None, true);
            continue;
        }
        let count = match kind {
            'H' | 'V' => 1,
            'M' | 'L' | 'T' => 2,
            'S' | 'Q' => 4,
            'C' => 6,
            'A' => 7,
            _ => return lines,
        };
        let mut n = [0.0; 7];
        for (i, v) in n.iter_mut().enumerate().take(count) {
            // An arc's two flags are single digits, often run together with what follows.
            let flag = (kind == 'A' && (i == 3 || i == 4)).then(|| rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',')).filter(|r| r.starts_with(['0', '1']));
            *v = match flag {
                Some(r) => {
                    rest = &r[1..];
                    f64::from(u8::from(r.starts_with('1')))
                }
                None => match next_number(&mut rest) {
                    Some(v) => v,
                    None => return lines,
                },
            };
        }
        let p = |i: usize| (base.0 + n[i], base.1 + n[i + 1]);
        let mirrored = |of: char| ctrl.filter(|(k, _)| *k == of).map_or(at, |(_, c)| (2.0 * at.0 - c.0, 2.0 * at.1 - c.1));
        if kind == 'M' {
            (start, at, ctrl, closed) = (p(0), p(0), None, false);
            lines.push(vec![at]);
            // Further pairs are lines.
            cmd = if cmd == 'm' { 'l' } else { 'L' };
            continue;
        }
        // A subpath may follow a `Z` with no move of its own: it starts where the last one did.
        if closed {
            lines.push(vec![at]);
        }
        closed = false;
        let chords: Vec<Point> = match kind {
            'H' => vec![(base.0 + n[0], at.1)],
            'V' => vec![(at.0, base.1 + n[0])],
            'L' => vec![p(0)],
            'A' => arc(at, (n[0], n[1]), n[2], n[3] > 0.0, n[4] > 0.0, p(5)),
            _ => {
                let (c1, c2, end) = match kind {
                    'C' => (p(0), p(2), p(4)),
                    'S' => (mirrored('C'), p(0), p(2)),
                    _ => {
                        let (q, end) = if kind == 'Q' { (p(0), p(2)) } else { (mirrored('Q'), p(0)) };
                        ctrl = Some(('Q', q));
                        let third = |a: Point| (a.0 + (q.0 - a.0) * 2.0 / 3.0, a.1 + (q.1 - a.1) * 2.0 / 3.0);
                        (third(at), third(end), end)
                    }
                };
                if matches!(kind, 'C' | 'S') {
                    ctrl = Some(('C', c2));
                }
                (1..=CHORDS)
                    .map(|i| f64::from(i) / f64::from(CHORDS))
                    .map(|t| {
                        let s = 1.0 - t;
                        let b = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
                        (b[0] * at.0 + b[1] * c1.0 + b[2] * c2.0 + b[3] * end.0, b[0] * at.1 + b[1] * c1.1 + b[2] * c2.1 + b[3] * end.1)
                    })
                    .collect()
            }
        };
        if !matches!(kind, 'C' | 'S' | 'Q' | 'T') {
            ctrl = None;
        }
        at = chords.last().copied().unwrap_or(at);
        lines.last_mut().into_iter().for_each(|l| l.extend_from_slice(&chords));
    }
}

/// An elliptical arc from `a` to `b` (SVG 1.1, F.6.5), in chords of at most a sixteenth turn.
fn arc(a: Point, (rx, ry): Point, turn: f64, large: bool, sweep: bool, b: Point) -> Vec<Point> {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-9 || ry < 1e-9 || a == b {
        return vec![b];
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (dx, dy) = ((a.0 - b.0) / 2.0, (a.1 - b.1) / 2.0);
    let (x, y) = (cos * dx + sin * dy, cos * dy - sin * dx);
    let fit = ((x / rx).powi(2) + (y / ry).powi(2)).sqrt().max(1.0);
    (rx, ry) = (rx * fit, ry * fit);
    let q = (rx * y).powi(2) + (ry * x).powi(2);
    let k = (((rx * ry).powi(2) - q).max(0.0) / q).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let from = ((y - cy) / ry).atan2((x - cx) / rx);
    let mut by = ((-y - cy) / ry).atan2((-x - cx) / rx) - from;
    if sweep && by < 0.0 {
        by += std::f64::consts::TAU;
    } else if !sweep && by > 0.0 {
        by -= std::f64::consts::TAU;
    }
    let mid = ((a.0 + b.0) / 2.0 + cos * cx - sin * cy, (a.1 + b.1) / 2.0 + sin * cx + cos * cy);
    let steps = (by.abs() / (std::f64::consts::TAU / 16.0)).ceil().max(1.0);
    std::iter::successors(Some(1.0), |i| (*i < steps).then_some(i + 1.0))
        .map(|i| (from + by * i / steps).sin_cos())
        .map(|(s, c)| (mid.0 + cos * rx * c - sin * ry * s, mid.1 + sin * rx * c + cos * ry * s))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Left, top, right and bottom of an outline.
    fn extent(lines: &[(Point, Point)]) -> [f64; 4] {
        lines.iter().flat_map(|(a, b)| [a, b]).fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |e, p| [e[0].min(p.0), e[1].min(p.1), e[2].max(p.0), e[3].max(p.1)])
    }

    #[test]
    fn every_icon_has_an_outline_that_fills_most_of_its_box() {
        for key in crate::icon_keys() {
            for style in [IconStyle::Color, IconStyle::Mono("#000000")] {
                let e = extent(&icon_outline(key, style));
                assert!(e[0] > -0.05 && e[1] > -0.05 && e[2] < 1.05 && e[3] < 1.05 && (e[2] - e[0]).max(e[3] - e[1]) > 0.5, "{key} {style:?}: {e:?}");
            }
        }
    }

    #[test]
    fn a_logo_drawn_on_a_solid_square_gets_round_corners_and_no_other_logo_does() {
        // Docs section 435.
        let square = |style| crate::icon_keys().into_iter().filter(|k| square_inset(k, style).is_some()).collect::<Vec<_>>();
        assert_eq!(square(IconStyle::Color), ["clickhouse", "dynamodb", "javascript", "typescript"]);
        assert_eq!(square(IconStyle::Mono("#000000")), ["clickhouse", "javascript"], "DynamoDB's one-ink mark has no square");
        let round = |key: &str| logo_document(key, IconStyle::Color, 0.25).unwrap();
        assert!(round("dynamodb").contains(r##"<rect x="0.000" y="0.000" width="128.000" height="128.000" rx="32.000"/>"##));
        assert!(round("typescript").contains(r##"<rect x="1.500" y="1.500" width="125.000" height="125.000" rx="32.000"/>"##), "the square itself, not its box");
        assert_eq!(Some(round("kafka")), icon_document("kafka", IconStyle::Color));
        // A frame would lose its corners, and a square with round ones has no need.
        for (body, solid) in [
            (r#"<path d="M0 0h10v10H0z"/>"#, true),
            (r#"<rect width="10" height="10"/>"#, true),
            (r#"<rect width="10" height="10" rx="2"/>"#, false),
            (r#"<path d="M0 0h10v10H0zM1 1v8h8V1z"/>"#, false),
            (r##"<rect width="10" height="10" fill="none" stroke="#000"/>"##, false),
            (r#"<path d="M0 0h10v10z"/>"#, false),
        ] {
            crate::register_icon("square-test", &format!(r#"<svg viewBox="0 0 10 10">{body}</svg>"#)).unwrap();
            assert_eq!(square_inset("square-test", IconStyle::Color).is_some(), solid, "{body}");
        }
    }

    #[test]
    fn an_outline_follows_groups_strokes_and_every_path_command() {
        let near = |svg: &str, want: [f64; 4]| {
            crate::register_icon("ink-test", svg).unwrap();
            let e = extent(&icon_outline("ink-test", IconStyle::Color));
            assert!(e.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.003), "{svg}: {e:?}, not {want:?}");
        };
        // A wide drawing is centred in the box; a group's transform and paint reach its shapes.
        near(r#"<svg viewBox="0 0 100 50"><g transform="translate(10 5) scale(2)"><rect x="5" y="5" width="20" height="10"/></g></svg>"#, [0.2, 0.4, 0.6, 0.6]);
        near(r##"<svg viewBox="0 0 10 10"><g fill="none" stroke="#000" stroke-width="2"><path d="M3 5h4"/></g></svg>"##, [0.2, 0.4, 0.8, 0.6]);
        // Definitions, faint shadows and unpainted shapes are not ink.
        near(
            r#"<svg viewBox="0 0 10 10"><defs><path d="M0 0h9v9z"/></defs><path fill="none" d="M0 0h9v9z"/><path opacity=".1" d="M0 0h9v9z"/><path d="M4 4h2v2z"/></svg>"#,
            [0.4, 0.4, 0.6, 0.6],
        );
        // Arcs with their flags run together, smooth curves, and a subpath after a `z`.
        near(r#"<svg viewBox="0 0 10 10"><path d="M2 5a3 3 0 016 0 3 3 0 01-6 0zM5 5L5 9z"/></svg>"#, [0.2, 0.2, 0.8, 0.9]);
        near(r#"<svg viewBox="0 0 10 10"><path d="M1 5C1 1 5 1 5 5S9 9 9 5"/></svg>"#, [0.1, 0.2, 0.9, 0.8]);
        near(r#"<svg viewBox="0 0 10 10"><path d="M1 5Q3 1 5 5T9 5"/></svg>"#, [0.1, 0.3, 0.9, 0.7]);
    }
}
