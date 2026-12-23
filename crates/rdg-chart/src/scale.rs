//! Scales: linear (with d3's `ticks`, `tickIncrement` and `nice`, ported exactly), band
//! (d3's `paddingInner` / `paddingOuter` semantics) and point (d3's `scalePoint`).

/// JavaScript's `Math.round`: halves round up (toward +∞), unlike `f64::round`.
fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// d3-array `tickSpec`: `(i1, i2, inc)`, where a negative `inc` means "divide by `-inc`"
/// (the reciprocal keeps steps like 0.1 exact).
fn tick_spec(start: f64, stop: f64, count: f64) -> (f64, f64, f64) {
    let (e10, e5, e2) = (50f64.sqrt(), 10f64.sqrt(), 2f64.sqrt());
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let factor = if error >= e10 {
        10.0
    } else if error >= e5 {
        5.0
    } else if error >= e2 {
        2.0
    } else {
        1.0
    };
    let (mut i1, mut i2, inc);
    if power < 0.0 {
        let k = 10f64.powf(-power) / factor;
        i1 = js_round(start * k);
        i2 = js_round(stop * k);
        if i1 / k < start {
            i1 += 1.0;
        }
        if i2 / k > stop {
            i2 -= 1.0;
        }
        inc = -k;
    } else {
        let k = 10f64.powf(power) * factor;
        i1 = js_round(start / k);
        i2 = js_round(stop / k);
        if i1 * k < start {
            i1 += 1.0;
        }
        if i2 * k > stop {
            i2 -= 1.0;
        }
        inc = k;
    }
    if i2 < i1 && (0.5..2.0).contains(&count) {
        return tick_spec(start, stop, count * 2.0);
    }
    (i1, i2, inc)
}

/// d3-array `ticks(start, stop, count)`: about `count` round values (1, 2 or 5 × 10ⁿ
/// apart) inside `[start, stop]`, in the domain's order.
pub fn ticks(start: f64, stop: f64, count: f64) -> Vec<f64> {
    if count.is_nan() || count <= 0.0 {
        return Vec::new();
    }
    if start == stop {
        return vec![start];
    }
    let reverse = stop < start;
    let (i1, i2, inc) = if reverse { tick_spec(stop, start, count) } else { tick_spec(start, stop, count) };
    if i1.is_nan() || i2.is_nan() || i2 < i1 {
        return Vec::new();
    }
    let n = (i2 - i1 + 1.0) as usize;
    (0..n)
        .map(|i| {
            let i = i as f64;
            let k = if reverse { i2 - i } else { i1 + i };
            if inc < 0.0 { k / -inc } else { k * inc }
        })
        .collect()
}

/// d3-array `tickIncrement`: the step `ticks` would use, negative for a reciprocal.
pub fn tick_increment(start: f64, stop: f64, count: f64) -> f64 {
    tick_spec(start, stop, count).2
}

/// d3-array `tickStep`: the signed step between ticks.
pub fn tick_step(start: f64, stop: f64, count: f64) -> f64 {
    let reverse = stop < start;
    let inc = if reverse { tick_increment(stop, start, count) } else { tick_increment(start, stop, count) };
    let step = if inc < 0.0 { 1.0 / -inc } else { inc };
    if reverse { -step } else { step }
}

/// d3-scale `linear.nice(count)`: the domain extended to round values; unchanged when
/// it does not settle within ten rounds, as in d3.
pub fn nice(domain: (f64, f64), count: f64) -> (f64, f64) {
    let reverse = domain.1 < domain.0;
    let (mut start, mut stop) = if reverse { (domain.1, domain.0) } else { domain };
    let mut prestep = None;
    for _ in 0..10 {
        let step = tick_increment(start, stop, count);
        if prestep == Some(step) {
            let (a, b) = (start + 0.0, stop + 0.0);
            return if reverse { (b, a) } else { (a, b) };
        } else if step > 0.0 {
            start = (start / step).floor() * step;
            stop = (stop / step).ceil() * step;
        } else if step < 0.0 {
            start = (start * step).ceil() / step;
            stop = (stop * step).floor() / step;
        } else {
            break;
        }
        prestep = Some(step);
    }
    domain
}

/// A linear map from a domain to a pixel range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Linear {
    pub domain: (f64, f64),
    pub range: (f64, f64),
}

impl Linear {
    pub fn map(&self, v: f64) -> f64 {
        let (d0, d1) = self.domain;
        let (r0, r1) = self.range;
        if d1 == d0 { r0 } else { r0 + (v - d0) / (d1 - d0) * (r1 - r0) }
    }
}

/// d3-scale `scaleBand` with `align` 0.5 and no rounding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub start: f64,
    pub step: f64,
    pub bandwidth: f64,
}

impl Band {
    pub fn new(n: usize, range: (f64, f64), padding_inner: f64, padding_outer: f64) -> Self {
        let (r0, r1) = range;
        let n = n as f64;
        let step = (r1 - r0) / (n - padding_inner + padding_outer * 2.0).max(1.0);
        let start = r0 + (r1 - r0 - step * (n - padding_inner)) * 0.5;
        Band { start, step, bandwidth: step * (1.0 - padding_inner) }
    }

    /// d3-scale `scalePoint` (a band scale with `paddingInner` 1): `n` points evenly
    /// along `range`, `padding` steps in from each end.
    pub fn point(n: usize, range: (f64, f64), padding: f64) -> Self {
        Band::new(n, range, 1.0, padding)
    }

    /// Start of band `i`.
    pub fn at(&self, i: usize) -> f64 {
        self.start + self.step * i as f64
    }

    /// The range length that gives `n` bands of `bandwidth` (inverse of [`Band::new`]).
    pub fn length_for(n: usize, bandwidth: f64, padding_inner: f64, padding_outer: f64) -> f64 {
        let step = bandwidth / (1.0 - padding_inner);
        step * (n as f64 - padding_inner + padding_outer * 2.0).max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_match_d3() {
        type Case = ((f64, f64, f64), &'static [f64]);
        let cases: &[Case] = &[
            ((0.0, 1.0, 10.0), &[0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0]),
            ((0.0, 10.0, 5.0), &[0.0, 2.0, 4.0, 6.0, 8.0, 10.0]),
            ((-7.0, 23.0, 6.0), &[-5.0, 0.0, 5.0, 10.0, 15.0, 20.0]),
            ((0.0012, 0.0097, 5.0), &[0.002, 0.004, 0.006, 0.008]),
            ((0.0, 1e6, 4.0), &[0.0, 200_000.0, 400_000.0, 600_000.0, 800_000.0, 1_000_000.0]),
            ((1.0, 0.0, 10.0), &[1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3, 0.2, 0.1, 0.0]),
            ((0.0, 0.0, 10.0), &[0.0]),
            ((-0.0012, 0.0012, 3.0), &[-0.001, 0.0, 0.001]),
        ];
        for &((a, b, n), want) in cases {
            // Exact equality: the reciprocal branch makes 0.3 the double nearest 3/10.
            assert_eq!(ticks(a, b, n), want, "ticks({a}, {b}, {n})");
        }
        assert!(ticks(0.0, 1.0, 0.0).is_empty());
        assert_eq!(tick_increment(0.0, 1.0, 10.0), -10.0);
        assert_eq!(tick_increment(0.0, 10.0, 5.0), 2.0);
        assert_eq!(tick_step(0.0, 1.0, 10.0), 0.1);
        assert_eq!(tick_step(10.0, 0.0, 5.0), -2.0);
    }

    #[test]
    fn nice_matches_d3() {
        let cases = [
            ((1.1, 10.9), 10.0, (1.0, 11.0)),
            ((10.9, 1.1), 10.0, (11.0, 1.0)),
            ((0.7, 11.001), 10.0, (0.0, 12.0)),
            ((123.1, 6.7), 10.0, (130.0, 0.0)),
            ((0.0, 0.49), 10.0, (0.0, 0.5)),
            ((0.0, 14.1), 5.0, (0.0, 20.0)),
            ((0.0, 15.0), 5.0, (0.0, 20.0)),
            ((-7.0, 23.0), 9.0, (-10.0, 25.0)),
        ];
        for (d, n, want) in cases {
            assert_eq!(nice(d, n), want, "nice({d:?}, {n})");
        }
    }

    #[test]
    fn band_positions_follow_d3() {
        let b = Band::new(3, (0.0, 120.0), 0.2, 0.1);
        assert_eq!((b.step, b.bandwidth), (40.0, 32.0));
        assert_eq!([b.at(0), b.at(1), b.at(2)], [4.0, 44.0, 84.0]);
        let len = Band::length_for(3, 32.0, 0.2, 0.1);
        assert!((len - 120.0).abs() < 1e-9);
        // d3: band().domain(["a", "b"]).range([0, 100]) with no padding.
        let b = Band::new(2, (0.0, 100.0), 0.0, 0.0);
        assert_eq!((b.at(1), b.bandwidth), (50.0, 50.0));
    }

    #[test]
    fn point_positions_follow_d3() {
        // d3: scalePoint().domain(["a", "b", "c"]).range([0, 100]).padding(0.5).
        let p = Band::point(3, (0.0, 100.0), 0.5);
        assert!((p.step - 100.0 / 3.0).abs() < 1e-9 && p.bandwidth == 0.0);
        assert!((p.at(0) - 50.0 / 3.0).abs() < 1e-9 && (p.at(1) - 50.0).abs() < 1e-9);
        // No padding: the ends sit on the range's ends; one point sits in the middle.
        assert_eq!([Band::point(2, (0.0, 100.0), 0.0).at(1), Band::point(1, (0.0, 100.0), 0.5).at(0)], [100.0, 50.0]);
    }

    #[test]
    fn a_linear_scale_maps_and_flips() {
        let s = Linear { domain: (0.0, 30.0), range: (360.0, 0.0) };
        assert_eq!(s.map(0.0), 360.0);
        assert_eq!(s.map(15.0), 180.0);
    }
}
