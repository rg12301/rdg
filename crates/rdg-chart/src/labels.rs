//! Labels along one axis without overlap.

/// Positions as near `wanted` as they can be (least squares) with neighbours at least
/// `gap` apart, in the same order as `wanted` (which must be ascending).
///
/// Weighted isotonic regression (pool adjacent violators) on `wanted[i] - i * gap`,
/// then the whole run is shifted to lie in `[lo, hi]`; a run longer than that starts
/// at `lo`.
pub fn spread(wanted: &[f64], gap: f64, lo: f64, hi: f64) -> Vec<f64> {
    // Blocks of pooled items: (sum of shifted targets, item count).
    let mut blocks: Vec<(f64, usize)> = Vec::with_capacity(wanted.len());
    for (i, &w) in wanted.iter().enumerate() {
        blocks.push((w - i as f64 * gap, 1));
        while let [.., (s0, n0), (s1, n1)] = blocks[..] {
            if s0 / n0 as f64 <= s1 / n1 as f64 {
                break;
            }
            blocks.pop();
            *blocks.last_mut().expect("two blocks were there") = (s0 + s1, n0 + n1);
        }
    }
    let mut out: Vec<f64> = blocks.iter().flat_map(|&(s, n)| std::iter::repeat_n(s / n as f64, n)).enumerate().map(|(i, u)| u + i as f64 * gap).collect();
    if let (Some(&first), Some(&last)) = (out.first(), out.last()) {
        let mut shift = (hi - last).min(0.0);
        if first + shift < lo {
            shift = lo - first;
        }
        out.iter_mut().for_each(|y| *y += shift);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn apart_labels_stay_where_they_are() {
        assert_eq!(spread(&[10.0, 40.0, 90.0], 14.0, 0.0, 100.0), [10.0, 40.0, 90.0]);
        assert!(spread(&[], 14.0, 0.0, 100.0).is_empty());
    }

    #[test]
    fn colliding_labels_share_the_move_and_keep_their_order() {
        // Two labels 4 apart with a gap of 14 move 5 each, about their mean.
        assert!(close(&spread(&[50.0, 54.0], 14.0, 0.0, 100.0), &[45.0, 59.0]));
        // A pile of three pools into one block centred on the mean target.
        let out = spread(&[30.0, 30.0, 30.0, 80.0], 10.0, 0.0, 100.0);
        assert!(close(&out, &[20.0, 30.0, 40.0, 80.0]), "{out:?}");
        for w in [[3.0, 5.0, 6.0, 7.0, 40.0, 41.0], [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]] {
            let out = spread(&w, 12.0, -100.0, 200.0);
            assert!(out.windows(2).all(|p| p[1] - p[0] >= 12.0 - 1e-9), "no overlap: {out:?}");
        }
    }

    #[test]
    fn the_run_is_shifted_inside_its_bounds() {
        assert!(close(&spread(&[95.0, 98.0], 10.0, 0.0, 100.0), &[90.0, 100.0]));
        assert!(close(&spread(&[-3.0, 30.0], 10.0, 0.0, 100.0), &[0.0, 33.0]));
        // Longer than the room: it starts at `lo`.
        assert!(close(&spread(&[5.0, 5.0, 5.0], 10.0, 0.0, 15.0), &[0.0, 10.0, 20.0]));
    }

    #[test]
    fn crowded_labels_part_symmetrically_in_any_order() {
        // Two labels wanting one spot part symmetrically about it.
        assert_eq!(spread(&[10.0, 10.0], 10.0, -100.0, 100.0), [5.0, 15.0]);
        // Three in a row: the middle one keeps its place.
        assert_eq!(spread(&[0.0, 1.0, 2.0], 10.0, -100.0, 100.0), [-9.0, 1.0, 11.0]);
        // Order is kept even when the wanted positions are out of order.
        let v = spread(&[30.0, 0.0, 5.0], 4.0, -100.0, 100.0);
        assert!(v.windows(2).all(|w| w[1] - w[0] >= 4.0 - 1e-9), "{v:?}");
    }
}
