//! Rounds the path data of an SVG document to two decimals. The build script runs it over
//! the full-colour logos; the library itself only compiles it for its tests.

use std::ops::Range;

/// `svg` with every `d="…"` rounded by [`round_path`]; one that does not parse stays as it
/// is, and nothing else changes.
pub fn round_svg(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut done = 0;
    for r in path_ranges(svg) {
        out.push_str(&svg[done..r.start]);
        let d = &svg[r.clone()];
        out.push_str(round_path(d).as_deref().unwrap_or(d));
        done = r.end;
    }
    out + &svg[done..]
}

/// Where the value of each `d` attribute stands in `svg`.
fn path_ranges(svg: &str) -> Vec<Range<usize>> {
    svg.match_indices("d=\"")
        // Not the end of `id="`.
        .filter(|&(i, _)| svg[..i].ends_with(|c: char| c.is_ascii_whitespace()))
        .filter_map(|(i, m)| {
            let start = i + m.len();
            Some(start..start + svg[start..].find('"')?)
        })
        .collect()
}

/// `d` with every position rounded, as an absolute position, to two decimals. Each command
/// keeps its kind and is written absolute or relative, whichever is shorter; the relative form
/// starts from the rounded current point, so rounding does not add up along the path. `None`
/// when `d` is not valid path data.
fn round_path(d: &str) -> Option<String> {
    // Written numbers are whole hundredths, so differences of them are exact.
    let hundredths = |v: f64| (v * 100.0).round() as i64;
    let mut out = String::with_capacity(d.len());
    // The current point and the subpath's start: as given, and as written.
    let (mut at, mut start) = ([0.0; 2], [0.0; 2]);
    let (mut at_out, mut start_out) = ([0; 2], [0; 2]);
    let (mut prev, mut last_number) = (' ', String::new());
    for (cmd, args) in segments(d)? {
        let kind = cmd.to_ascii_lowercase();
        if kind == 'z' {
            out.push('z');
            (at, at_out) = (start, start_out);
            (prev, last_number) = ('z', String::new());
            continue;
        }
        // An arc's radii, rotation and flags are no positions.
        let (head, coords) = args.split_at(if kind == 'a' { 5 } else { 0 });
        let axis = |j: usize| if kind == 'v' { 1 } else { j % 2 };
        let given: Vec<f64> = coords.iter().enumerate().map(|(j, v)| if cmd == kind { v + at[axis(j)] } else { *v }).collect();
        let mut absolute: Vec<i64> = head.iter().map(|v| hundredths(*v)).collect();
        let mut relative = absolute.clone();
        absolute.extend(given.iter().map(|v| hundredths(*v)));
        relative.extend(given.iter().enumerate().map(|(j, v)| hundredths(*v) - at_out[axis(j)]));
        for (j, v) in given.iter().enumerate() {
            at[axis(j)] = *v;
            at_out[axis(j)] = hundredths(*v);
        }
        if kind == 'm' {
            (start, start_out) = (at, at_out);
        }
        let upper = cmd.to_ascii_uppercase();
        let (abs_text, abs_last) = command_text(upper, &absolute, prev, &last_number);
        let (rel_text, rel_last) = command_text(kind, &relative, prev, &last_number);
        if rel_text.len() <= abs_text.len() {
            out.push_str(&rel_text);
            (prev, last_number) = (kind, rel_last);
        } else {
            out.push_str(&abs_text);
            (prev, last_number) = (upper, abs_last);
        }
    }
    Some(out)
}

/// One command as written after `prev`, whose last number is `last`, and its own last number.
/// The letter is left out where it is implied, a space where two numbers cannot run together.
fn command_text(letter: char, args: &[i64], prev: char, last: &str) -> (String, String) {
    let implied = match prev {
        'm' => 'l',
        'M' => 'L',
        p => p,
    };
    let (mut text, mut last) = if letter == implied { (String::new(), last.to_string()) } else { (letter.to_string(), String::new()) };
    for &v in args {
        let number = number_text(v);
        if !(last.is_empty() || number.starts_with('-') || number.starts_with('.') && last.contains('.')) {
            text.push(' ');
        }
        text.push_str(&number);
        last = number;
    }
    (text, last)
}

/// The shortest text of a number of hundredths: `-.5`, `12`, `3.07`.
fn number_text(hundredths: i64) -> String {
    let sign = if hundredths < 0 { "-" } else { "" };
    let (whole, part) = (hundredths.abs() / 100, hundredths.abs() % 100);
    let whole_text = if whole == 0 && part != 0 { String::new() } else { whole.to_string() };
    match part {
        0 => format!("{sign}{whole_text}"),
        p if p % 10 == 0 => format!("{sign}{whole_text}.{}", p / 10),
        p => format!("{sign}{whole_text}.{p:02}"),
    }
}

/// The path's commands with their numbers, implicit repeats written out.
fn segments(d: &str) -> Option<Vec<(char, Vec<f64>)>> {
    let skip = |s: &str| s.trim_start_matches([' ', ',', '\t', '\r', '\n']).len();
    let mut out: Vec<(char, Vec<f64>)> = Vec::new();
    let mut rest = &d[d.len() - skip(d)..];
    while let Some(c) = rest.chars().next() {
        let cmd = if c.is_ascii_alphabetic() {
            rest = &rest[1..];
            c
        } else {
            match out.last()?.0 {
                'm' => 'l',
                'M' => 'L',
                'z' | 'Z' => return None,
                p => p,
            }
        };
        if out.is_empty() && !matches!(cmd, 'm' | 'M') {
            return None;
        }
        let count = match cmd.to_ascii_lowercase() {
            'z' => 0,
            'h' | 'v' => 1,
            'm' | 'l' | 't' => 2,
            's' | 'q' => 4,
            'c' => 6,
            'a' => 7,
            _ => return None,
        };
        let mut args = Vec::with_capacity(count);
        for j in 0..count {
            rest = &rest[rest.len() - skip(rest)..];
            // An arc's flags are one digit each and may stand without separators.
            let len = if count == 7 && matches!(j, 3 | 4) { usize::from(rest.starts_with(['0', '1'])) } else { number_len(rest) };
            // The bound keeps the hundredths well inside an `i64`.
            args.push(rest[..len].parse().ok().filter(|v: &f64| v.abs() < 1e9)?);
            rest = &rest[len..];
        }
        out.push((cmd, args));
        rest = &rest[rest.len() - skip(rest)..];
    }
    Some(out)
}

/// The length of the number `s` starts with (`1.5` of `1.5.5`), 0 when there is none.
fn number_len(s: &str) -> usize {
    let b = s.as_bytes();
    let digits = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let sign = |i: usize| usize::from(matches!(b.get(i), Some(b'+' | b'-')));
    let mut i = sign(0);
    let whole = digits(i);
    i += whole;
    let mut part = 0;
    if b.get(i) == Some(&b'.') {
        part = digits(i + 1);
        i += 1 + part;
    }
    if whole + part == 0 {
        return 0;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let from = i + 1 + sign(i + 1);
        if digits(from) > 0 {
            i = from + digits(from);
        }
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every number of `d` with positions made absolute, one list per command.
    fn positions(d: &str) -> Vec<(char, Vec<f64>)> {
        let (mut x, mut y, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0);
        let mut out = segments(d).unwrap_or_else(|| panic!("does not parse: {d}"));
        for (cmd, v) in &mut out {
            let (ox, oy) = if cmd.is_ascii_lowercase() { (x, y) } else { (0.0, 0.0) };
            *cmd = cmd.to_ascii_lowercase();
            match (*cmd, v.as_mut_slice()) {
                ('z', _) => (x, y) = (sx, sy),
                ('h', [a]) => {
                    *a += ox;
                    x = *a;
                }
                ('v', [a]) => {
                    *a += oy;
                    y = *a;
                }
                ('a', [.., a, b]) => {
                    (*a, *b) = (*a + ox, *b + oy);
                    (x, y) = (*a, *b);
                }
                (_, pairs) => {
                    for p in pairs.chunks_mut(2) {
                        (p[0], p[1]) = (p[0] + ox, p[1] + oy);
                        (x, y) = (p[0], p[1]);
                    }
                }
            }
            if *cmd == 'm' {
                (sx, sy) = (x, y);
            }
        }
        out
    }

    /// The same commands, and no number further than half a hundredth from where it was.
    fn assert_close(before: &str, after: &str) {
        let (a, b) = (positions(before), positions(after));
        assert_eq!(a.len(), b.len(), "{before}\n{after}");
        for ((ka, va), (kb, vb)) in a.iter().zip(&b) {
            assert_eq!(ka, kb, "{before}\n{after}");
            assert!(va.iter().zip(vb).all(|(p, q)| (p - q).abs() < 0.005 + 1e-6), "{ka} {va:?} became {vb:?}");
        }
    }

    #[test]
    fn a_chain_of_small_relative_steps_does_not_drift() {
        let d = format!("M1 1{}", "l.004 .004".repeat(100));
        let rounded = round_path(&d).unwrap();
        assert_close(&d, &rounded);
        let end = positions(&rounded).pop().unwrap().1;
        assert!((end[0] - 1.4).abs() < 0.005 && (end[1] - 1.4).abs() < 0.005, "{end:?}");
        // The start of a closed subpath is where the next relative command begins.
        assert_close("m1.004 1.004l5 0 0 5zl1.004 1.004zm.004.004h1", &round_path("m1.004 1.004l5 0 0 5zl1.004 1.004zm.004.004h1").unwrap());
    }

    #[test]
    fn path_data_is_read_and_written_compactly() {
        for (d, rounded) in [
            // Flags without separators, then a number that begins at once.
            ("M10 10a2 2 0 013.5.5", "m10 10a2 2 0 0 1 3.5.5"),
            // Pairs after `m` are lines, relative ones too.
            ("m1 1 2 2 3 3", "m1 1 2 2 3 3"),
            ("M100 100 1 1 2 2", "m100 100L1 1l1 1"),
            // Numbers that run together, exponents, signs, trailing zeros.
            ("M1.5.5L-.5e-1+2.500", "m1.5.5-1.55 2"),
            ("M0 0h-0.001v10.10V3", "m0 0h0v10.1V3"),
            ("M 50,50 H 51 V 52 Z", "m50 50h1v2z"),
        ] {
            assert_eq!(round_path(d).as_deref(), Some(rounded), "{d}");
        }
    }

    #[test]
    fn only_path_data_that_parses_changes() {
        for bad in ["M1.234 5.678 L", "M1.234 5.678 9", "M1.234 5.678x", "1.234 5.678", "L1.234 5.678", "M1.234 5.678z4", "M0 0a1 1 0 2 0 1.234 1", "M1.234 é", "M1.234 1e999"] {
            assert_eq!(round_path(bad), None, "{bad}");
            let svg = format!(r#"<path d="{bad}"/>"#);
            assert_eq!(round_svg(&svg), svg);
        }
        assert_eq!(
            round_svg("<g id=\"M1.234 1\" r=\"1.234\"><path\nd=\"M1.234 1\" x=\"1.234\"/></g>"),
            "<g id=\"M1.234 1\" r=\"1.234\"><path\nd=\"m1.23 1\" x=\"1.234\"/></g>"
        );
    }

    #[test]
    fn every_embedded_logo_is_its_file_with_path_data_at_two_decimals() {
        let without_paths = |svg: &str| path_ranges(svg).iter().rev().fold(svg.to_string(), |mut s, r| {
            s.replace_range(r.clone(), "");
            s
        });
        for (key, embedded) in crate::COLOR_ICONS {
            let source = std::fs::read_to_string(format!("{}/assets/color/{key}.svg", env!("CARGO_MANIFEST_DIR"))).unwrap();
            assert_eq!(without_paths(&source), without_paths(embedded), "{key}");
            for (a, b) in path_ranges(&source).into_iter().zip(path_ranges(embedded)) {
                let d = &embedded[b];
                assert_close(&source[a], d);
                let decimals = d.split('.').skip(1).map(|t| t.bytes().take_while(u8::is_ascii_digit).count());
                assert!(decimals.max().unwrap_or(0) <= 2 && !d.contains(['e', 'E']), "{key}: {d}");
            }
        }
    }
}
