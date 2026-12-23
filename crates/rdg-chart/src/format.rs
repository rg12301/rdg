//! Number formatting for ticks and value labels.
//!
//! One format per axis: the precision comes from the tick step, so every tick shows the
//! same number of decimals. Values under 10,000 are written in full with thousands
//! separators; from 10,000 up they are compact SI (`10K`, `2.5M`, `1.2B`, with `G`
//! written `B`), one prefix per axis. Negatives take a real minus sign (U+2212).

use rdg_schema::chart::NumberFormat;

/// How the numbers of one axis are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    style: Style,
    /// Power of ten the SI prefix stands for (0, 3, 6, 9, 12).
    prefix: i32,
    decimals: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    Plain,
    Si,
    Percent,
}

/// `floor(log10(|x|))`, read off the exact decimal exponent (0 for 0).
pub fn exponent(x: f64) -> i32 {
    let s = format!("{:e}", x.abs());
    s.rsplit_once('e').and_then(|(_, e)| e.parse().ok()).unwrap_or(0)
}

/// Decimals needed to show every value exactly, at most `cap`.
fn needed_decimals(values: impl Iterator<Item = f64> + Clone, cap: usize) -> usize {
    (0..cap)
        .find(|&d| {
            let k = 10f64.powi(d as i32);
            values.clone().all(|v| {
                let x = v * k;
                (x - x.round()).abs() <= 1e-9 * x.abs().max(1.0)
            })
        })
        .unwrap_or(cap)
}

impl Format {
    /// The format of an axis whose ticks are `step` apart and reach `max_abs`.
    /// `percent`: the values are shares (0–1) written as `0% … 100%`.
    pub fn for_ticks(step: f64, max_abs: f64, mode: NumberFormat, percent: bool) -> Format {
        if percent {
            let decimals = (-exponent(step * 100.0)).max(0) as usize;
            return Format { style: Style::Percent, prefix: 0, decimals };
        }
        let si = match mode {
            NumberFormat::Si => true,
            NumberFormat::Full => false,
            NumberFormat::Auto => max_abs >= 1e4,
        };
        let prefix = if si { (exponent(max_abs).div_euclid(3) * 3).clamp(0, 12) } else { 0 };
        let decimals = (prefix - exponent(step)).max(0) as usize;
        Format { style: if prefix > 0 { Style::Si } else { Style::Plain }, prefix, decimals }
    }

    /// The format of value labels on an axis written in `self`: the same style and
    /// prefix, with as many decimals as the values need (at most 2 in full, 1 compact).
    pub fn for_values(&self, values: &[f64]) -> Format {
        let decimals = match self.style {
            Style::Percent => 0,
            Style::Plain => needed_decimals(values.iter().copied(), 2),
            Style::Si => {
                let k = 10f64.powi(self.prefix);
                needed_decimals(values.iter().map(|v| v / k), 1)
            }
        };
        Format { decimals, ..*self }
    }

    pub fn format(&self, v: f64) -> String {
        if v == 0.0 {
            return if self.style == Style::Percent { "0%".into() } else { "0".into() };
        }
        match self.style {
            Style::Plain => plain(v, self.decimals),
            Style::Percent => format!("{}%", plain(v * 100.0, self.decimals)),
            Style::Si => {
                let suffix = match self.prefix {
                    3 => "K",
                    6 => "M",
                    9 => "B",
                    _ => "T",
                };
                format!("{}{suffix}", plain(v / 10f64.powi(self.prefix), self.decimals))
            }
        }
    }
}

/// `v` with `decimals` decimals, thousands separators and a real minus sign.
fn plain(v: f64, decimals: usize) -> String {
    let digits = format!("{:.decimals$}", v.abs());
    let (int, frac) = digits.split_once('.').map_or((digits.as_str(), None), |(i, f)| (i, Some(f)));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    if let Some(f) = frac {
        grouped.push('.');
        grouped.push_str(f);
    }
    let is_zero = digits.chars().all(|c| c == '0' || c == '.');
    if v < 0.0 && !is_zero { format!("\u{2212}{grouped}") } else { grouped }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(ticks: &[f64], mode: NumberFormat) -> Vec<String> {
        let step = ticks[1] - ticks[0];
        let max = ticks.iter().fold(0f64, |m, t| m.max(t.abs()));
        let f = Format::for_ticks(step, max, mode, false);
        ticks.iter().map(|&t| f.format(t)).collect()
    }

    #[test]
    fn ticks_under_ten_thousand_are_written_in_full() {
        assert_eq!(axis(&[0.0, 2000.0, 4000.0, 6000.0, 8000.0], NumberFormat::Auto), ["0", "2,000", "4,000", "6,000", "8,000"]);
        assert_eq!(axis(&[0.0, 0.2, 0.4], NumberFormat::Auto), ["0", "0.2", "0.4"]);
        assert_eq!(axis(&[-10.0, -5.0, 0.0, 5.0], NumberFormat::Auto), ["\u{2212}10", "\u{2212}5", "0", "5"]);
    }

    #[test]
    fn ticks_from_ten_thousand_are_compact_with_one_precision() {
        assert_eq!(axis(&[0.0, 5000.0, 10000.0], NumberFormat::Auto), ["0", "5K", "10K"]);
        assert_eq!(axis(&[0.0, 500_000.0, 1_000_000.0, 1_500_000.0], NumberFormat::Auto), ["0", "0.5M", "1.0M", "1.5M"]);
        assert_eq!(axis(&[1.0e9, 1.2e9], NumberFormat::Auto), ["1.0B", "1.2B"]);
        assert_eq!(axis(&[0.0, 20_000.0, 40_000.0], NumberFormat::Full), ["0", "20,000", "40,000"]);
        assert_eq!(axis(&[0.0, 500.0, 1000.0], NumberFormat::Si), ["0", "0.5K", "1.0K"]);
    }

    #[test]
    fn percent_axes_and_value_labels() {
        let f = Format::for_ticks(0.2, 1.0, NumberFormat::Auto, true);
        assert_eq!([0.0, 0.2, 1.0].map(|v| f.format(v)), ["0%", "20%", "100%"]);
        let axis = Format::for_ticks(5.0, 30.0, NumberFormat::Auto, false);
        assert_eq!(axis.for_values(&[12.0, 15.5]).format(15.5), "15.5");
        assert_eq!(axis.for_values(&[12.0, 15.0]).format(-15.0), "\u{2212}15");
        let si = Format::for_ticks(5000.0, 20000.0, NumberFormat::Auto, false);
        assert_eq!(si.for_values(&[12_345.0]).format(12_345.0), "12.3K");
        assert_eq!(exponent(0.00123), -3);
        assert_eq!(exponent(1000.0), 3);
    }
}
