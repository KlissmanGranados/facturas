//! Metrics of the standard PDF Helvetica fonts in WinAnsiEncoding.
//!
//! Widths come from the Adobe Core 14 AFM files:
//! Copyright (c) 1985, 1987, 1989, 1990, 1997 Adobe Systems Incorporated.
//! All Rights Reserved. The AFM files may be used, copied, and distributed for
//! any purpose and without charge, with or without modification, provided that
//! all copyright notices are retained.

const UNITS_PER_EM: f32 = 1000.0;
const FIRST_CODE: u8 = 32;
const REPLACEMENT: u8 = b'?';
const SPACE: u8 = b' ';
const PRINTABLE_ASCII: std::ops::RangeInclusive<u32> = 0x20..=0x7E;
const LATIN1_UPPER_HALF: std::ops::RangeInclusive<u32> = 0xA0..=0xFF;

/// Windows-1252 code points 0x80..=0x9F that differ from Latin-1.
const WIN_ANSI_EXTRAS: [(char, u8); 27] = [
    ('€', 0x80),
    ('‚', 0x82),
    ('ƒ', 0x83),
    ('„', 0x84),
    ('…', 0x85),
    ('†', 0x86),
    ('‡', 0x87),
    ('ˆ', 0x88),
    ('‰', 0x89),
    ('Š', 0x8A),
    ('‹', 0x8B),
    ('Œ', 0x8C),
    ('Ž', 0x8E),
    ('‘', 0x91),
    ('’', 0x92),
    ('“', 0x93),
    ('”', 0x94),
    ('•', 0x95),
    ('–', 0x96),
    ('—', 0x97),
    ('˜', 0x98),
    ('™', 0x99),
    ('š', 0x9A),
    ('›', 0x9B),
    ('œ', 0x9C),
    ('ž', 0x9E),
    ('Ÿ', 0x9F),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Regular,
    Bold,
}

impl Font {
    pub const ALL: [Font; 2] = [Font::Regular, Font::Bold];

    pub fn resource(self) -> &'static str {
        match self {
            Self::Regular => "F1",
            Self::Bold => "F2",
        }
    }

    pub fn base_name(self) -> &'static str {
        match self {
            Self::Regular => "Helvetica",
            Self::Bold => "Helvetica-Bold",
        }
    }

    fn widths(self) -> &'static [u16; 224] {
        match self {
            Self::Regular => &HELVETICA,
            Self::Bold => &HELVETICA_BOLD,
        }
    }

    /// Width in points of `text` set at `size`.
    pub fn width(self, text: &str, size: f32) -> f32 {
        let units: u32 = encode(text)
            .iter()
            .map(|byte| u32::from(self.widths()[usize::from(byte - FIRST_CODE)]))
            .sum();
        units as f32 * size / UNITS_PER_EM
    }
}

/// Encodes one character in WinAnsiEncoding; unsupported characters become `?`
/// and whitespace controls become a space.
pub fn encode_char(c: char) -> u8 {
    let code = u32::from(c);
    if PRINTABLE_ASCII.contains(&code) || LATIN1_UPPER_HALF.contains(&code) {
        return code as u8;
    }
    if c.is_whitespace() {
        return SPACE;
    }
    WIN_ANSI_EXTRAS
        .iter()
        .find(|(candidate, _)| *candidate == c)
        .map(|(_, byte)| *byte)
        .unwrap_or(REPLACEMENT)
}

pub fn encode(text: &str) -> Vec<u8> {
    text.chars().map(encode_char).collect()
}

const HELVETICA: [u16; 224] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
    350, 556, 350, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350, 350,
    222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 350, 500, 667, 278, 333, 556,
    556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333, 400, 584, 333, 333, 333, 556,
    537, 278, 333, 333, 365, 556, 834, 834, 834, 611, 667, 667, 667, 667, 667, 667, 1000, 722, 667,
    667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722,
    722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278,
    278, 556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
];
const HELVETICA_BOLD: [u16; 224] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
    350, 556, 350, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350, 350,
    278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 350, 500, 667, 278, 333, 556,
    556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333, 400, 584, 333, 333, 333, 611,
    556, 278, 333, 333, 365, 556, 834, 834, 834, 611, 722, 722, 722, 722, 722, 722, 1000, 722, 667,
    667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722,
    722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278,
    278, 611, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_spanish_text_and_replaces_the_rest() {
        assert_eq!(encode("Año €5"), vec![b'A', 0xF1, b'o', b' ', 0x80, b'5']);
        assert_eq!(encode("a\tb→"), b"a b?".to_vec());
    }

    #[test]
    fn widths_match_the_afm_metrics() {
        assert_eq!(Font::Regular.width("0123456789", 10.0), 55.6);
        assert_eq!(Font::Bold.width("W", 1000.0), 944.0);
        assert_eq!(Font::Regular.width("ñ", 1000.0), 556.0);
        assert!(Font::Bold.width("Total", 10.0) > Font::Regular.width("Total", 10.0));
    }
}
