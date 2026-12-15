//! The pure counting core of tally: no I/O policy lives here.
//!
//! Input is read one line at a time, so memory is bounded by the longest
//! line; an input with no newline is buffered whole.

use std::io::{self, BufRead};
use unicode_segmentation::UnicodeSegmentation;

/// The UTF-8 byte order mark.
const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// Line, word, character and byte totals for one input.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Counts {
    /// Number of `\n`-terminated lines.
    pub lines: u64,
    /// Number of UAX #29 words.
    pub words: u64,
    /// Number of extended grapheme clusters, line terminators included.
    pub chars: u64,
    /// Exact number of bytes read.
    pub bytes: u64,
}

impl std::ops::AddAssign for Counts {
    /// Adds each field of `rhs` to the matching field of `self`.
    fn add_assign(&mut self, rhs: Self) {
        self.lines += rhs.lines;
        self.words += rhs.words;
        self.chars += rhs.chars;
        self.bytes += rhs.bytes;
    }
}

/// The result of counting one input.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tally {
    /// The totals.
    pub counts: Counts,
    /// True when any part of the input was not valid UTF-8.
    pub invalid_utf8: bool,
}

/// Counts lines, words, characters and bytes of `reader`, one line at a time.
///
/// Memory is bounded by the longest line: one line buffer is reused, and an
/// input with no newline is buffered whole. A leading byte order
/// mark counts as bytes only. Invalid UTF-8 is decoded lossily, each invalid
/// sequence becoming one replacement character, and flagged in the result.
///
/// # Errors
///
/// Returns the reader's error if a read fails.
pub fn count<R: BufRead>(mut reader: R) -> io::Result<Tally> {
    let mut buf = Vec::new();
    let mut counts = Counts::default();
    let mut invalid_utf8 = false;
    let mut first = true;
    loop {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        counts.bytes += n as u64;
        if buf.ends_with(b"\n") {
            counts.lines += 1;
        }
        let body = if first && buf.starts_with(&BOM) {
            &buf[BOM.len()..]
        } else {
            &buf[..]
        };
        first = false;
        let text = String::from_utf8_lossy(body);
        if matches!(text, std::borrow::Cow::Owned(_)) {
            invalid_utf8 = true;
        }
        counts.chars += text.graphemes(true).count() as u64;
        counts.words += text.unicode_words().count() as u64;
    }
    Ok(Tally {
        counts,
        invalid_utf8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor, Read};

    type Row = (&'static str, &'static [u8], [u64; 4], bool);

    const FIXTURES: &[Row] = &[
        ("empty", b"", [0, 0, 0, 0], false),
        ("unterminated", b"hello world", [0, 2, 11, 11], false),
        (
            "punctuation",
            b"Hello, world! ... can't\n",
            [1, 3, 24, 24],
            false,
        ),
        (
            "zwj family",
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}\n".as_bytes(),
            [1, 0, 2, 26],
            false,
        ),
        (
            "flag",
            "\u{1F1EF}\u{1F1F5}\n".as_bytes(),
            [1, 0, 2, 9],
            false,
        ),
        ("combining", "e\u{301}\n".as_bytes(), [1, 1, 2, 4], false),
        (
            "hangul jamo",
            "\u{1100}\u{1161}\u{11A8}\n".as_bytes(),
            [1, 1, 2, 10],
            false,
        ),
        (
            "cjk",
            "\u{65E5}\u{672C}\u{8A9E}\n".as_bytes(),
            [1, 3, 4, 10],
            false,
        ),
        ("crlf", b"a b\r\nc\r\n", [2, 3, 6, 8], false),
        ("bom", "\u{FEFF}hi\n".as_bytes(), [1, 1, 3, 6], false),
        (
            "bom not leading",
            "a\n\u{FEFF}b\n".as_bytes(),
            [2, 2, 5, 7],
            false,
        ),
        ("invalid utf-8", b"a\xFFb\n", [1, 2, 4, 4], true),
    ];

    #[test]
    fn fixtures() {
        for (label, input, want, invalid) in FIXTURES {
            let got = count(Cursor::new(*input)).unwrap();
            let c = got.counts;
            assert_eq!([c.lines, c.words, c.chars, c.bytes], *want, "{label}");
            assert_eq!(got.invalid_utf8, *invalid, "{label}");
        }
    }

    /// Yields `ab\n` repeatedly, `remaining` times, without a prebuilt buffer.
    struct Gen {
        remaining: u32,
        offset: usize,
    }

    impl Read for Gen {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            const UNIT: &[u8] = b"ab\n";
            let mut written = 0;
            while written < out.len() && self.remaining > 0 {
                out[written] = UNIT[self.offset];
                written += 1;
                self.offset += 1;
                if self.offset == UNIT.len() {
                    self.offset = 0;
                    self.remaining -= 1;
                }
            }
            Ok(written)
        }
    }

    #[test]
    fn streams_generated_input() {
        let reader = BufReader::with_capacity(
            8192,
            Gen {
                remaining: 100_000,
                offset: 0,
            },
        );
        let c = count(reader).unwrap().counts;
        assert_eq!(
            (c.lines, c.words, c.chars, c.bytes),
            (100_000, 100_000, 300_000, 300_000)
        );
    }

    #[test]
    fn add_assign_sums_fields() {
        let mut a = Counts {
            lines: 1,
            words: 2,
            chars: 3,
            bytes: 4,
        };
        a += Counts {
            lines: 10,
            words: 20,
            chars: 30,
            bytes: 40,
        };
        assert_eq!(
            a,
            Counts {
                lines: 11,
                words: 22,
                chars: 33,
                bytes: 44
            }
        );
    }

    struct Failing;

    impl Read for Failing {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("boom"))
        }
    }

    #[test]
    fn read_error_propagates() {
        assert!(count(BufReader::new(Failing)).is_err());
    }
}
