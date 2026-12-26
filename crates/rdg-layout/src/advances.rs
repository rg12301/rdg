//! The width of text in a proportional family: each glyph's own advance in a
//! Helvetica-class sans (docs section 413). Helvetica and Arial share these numbers, and
//! so do their usual stand-ins (Liberation Sans, Arimo, Nimbus Sans).

/// The `font.char_width_ratio` of a theme set in such a family.
pub(crate) const AVERAGE: f64 = 0.55;

/// Advances of U+0020 to U+007E in 1/1000 em, from Helvetica.
const ASCII: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
/// The same in Helvetica Bold.
const ASCII_BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611,
    975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556,
    333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611,
    611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];
/// Advances of U+00A0 to U+00FF in 1/1000 em, from Helvetica.
const LATIN: [u16; 96] = [
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 0, 737, 333,
    400, 549, 333, 333, 333, 576, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 549, 611, 556, 556, 556, 556, 500, 556, 500,
];
/// The same in Helvetica Bold.
const LATIN_BOLD: [u16; 96] = [
    278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 0, 737, 333,
    400, 549, 333, 333, 333, 576, 556, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278,
    611, 611, 611, 611, 611, 611, 611, 549, 611, 611, 611, 611, 611, 556, 611, 556,
];

/// Width of `text` in em.
pub(crate) fn em_width(text: &str, bold: bool) -> f64 {
    let (ascii, latin) = if bold { (&ASCII_BOLD, &LATIN_BOLD) } else { (&ASCII, &LATIN) };
    text.chars().map(|c| f64::from(advance(c, ascii, latin, bold))).sum::<f64>() / 1000.0
}

/// One character's advance in 1/1000 em. Where Helvetica and Arial differ, or another face
/// stands in for a missing glyph, the wider: room to spare beats text past its plate.
fn advance(c: char, ascii: &[u16; 95], latin: &[u16; 96], bold: bool) -> u16 {
    match c {
        '\u{b7}' => 333,
        ' '..='~' => ascii[c as usize - 0x20],
        '\u{a0}'..='\u{ff}' => latin[c as usize - 0xa0],
        '\u{2013}' => 556,
        '\u{2018}' | '\u{2019}' => 278,
        '\u{201c}' | '\u{201d}' => if bold { 500 } else { 333 },
        '\u{2022}' => 350,
        // Other alphabets run a little wider than Latin; symbols, CJK and emoji fill the em.
        _ if c < '\u{1100}' => 650,
        _ => 1000,
    }
}

#[cfg(test)]
mod tests {
    use crate::DesignTokens;

    #[test]
    fn a_label_in_a_proportional_family_is_as_wide_as_its_letters() {
        let t = DesignTokens { proportional: true, char_width_ratio: 0.55, ..DesignTokens::default() };
        // Within 1 px (less where Helvetica kerns) of what rsvg-convert draws in Helvetica.
        for (text, bold, want) in [("MMR", false, 238.8), ("win notice", false, 444.6), ("GeoDNS", true, 405.6), ("Ação · café", false, 505.8)] {
            let w = t.text_width(text, 100.0, bold);
            assert!((w - want).abs() < 1e-6, "`{text}` is {w} wide, not {want}");
        }
        assert!(crate::edge_label_size("MMR", &t).0 > crate::edge_label_size("ill", &t).0 + 5.0, "a plate follows its letters, not their count");
        let mono = DesignTokens::default();
        assert_eq!(crate::edge_label_size("MMR", &mono), crate::edge_label_size("ill", &mono), "a monospace family's do not");
    }
}
