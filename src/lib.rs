//! The pure counting core of tally: no I/O policy lives here.
//!
//! Input is read in fixed-size chunks and segmented as it arrives. Text whose
//! grapheme cluster or word boundaries still depend on what follows is carried
//! into the next step, and that carry has a hard cap, so memory is bounded by
//! the chunk size plus the carry cap whatever the line length.

use std::io::{self, BufRead, ErrorKind, Read};
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// The UTF-8 byte order mark, as decoded.
const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// The most bytes read from the input per step.
const CHUNK_SIZE: usize = 64 * 1024;

/// The most decoded text held between steps, in bytes.
const MAX_CARRY: usize = 8 * 1024;

/// How many trailing word segments stay in the carry after a step. The last
/// ones can still merge with text that has not arrived (`can` `'` + `t`), so
/// only boundaries this far back are settled.
const KEEP_SEGMENTS: usize = 3;

/// How many recent word segment starts are remembered when looking for a
/// settled boundary that is also a grapheme cluster boundary.
const CUT_CANDIDATES: usize = 8;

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

/// Counts lines, words, characters and bytes of `reader`.
///
/// The input is read in chunks of a fixed size and never buffered whole:
/// memory is bounded by the chunk size plus a capped carry of text whose
/// boundaries are still undecided, whatever the line length, and a token with
/// no internal boundary is still counted exactly. A leading byte order mark
/// counts as bytes only. Invalid UTF-8 is decoded lossily, each invalid
/// sequence becoming one replacement character, and flagged in the result.
///
/// # Errors
///
/// Returns the reader's error if a read fails.
pub fn count<R: BufRead>(reader: R) -> io::Result<Tally> {
    count_chunked(reader, CHUNK_SIZE)
}

/// Counts `reader`, reading at most `chunk_size` bytes per step.
fn count_chunked<R: Read>(reader: R, chunk_size: usize) -> io::Result<Tally> {
    Counter::run(reader, chunk_size, MAX_CARRY).map(|counter| counter.tally())
}

/// The running state of one count.
struct Counter {
    counts: Counts,
    invalid_utf8: bool,
    /// The start of a UTF-8 sequence cut off by the end of the last read.
    pending: [u8; 4],
    pending_len: usize,
    /// True until the first character is decoded, which may be a byte order mark.
    at_start: bool,
    /// Decoded text whose grapheme clusters and words are not all counted yet.
    carry: String,
    /// Input bytes decoded per step.
    feed: usize,
    /// Carry length above which the carry is folded.
    fold_at: usize,
    /// The first word segment of the carry is already counted.
    word_counted: bool,
    /// How many leading grapheme clusters of the carry are already counted.
    graphemes_counted: usize,
    /// The largest read buffer plus carry capacity seen.
    #[cfg(test)]
    peak: usize,
}

impl Counter {
    fn new(max_carry: usize) -> Self {
        let feed = (max_carry / 8).max(1);
        Self {
            counts: Counts::default(),
            invalid_utf8: false,
            pending: [0; 4],
            pending_len: 0,
            at_start: true,
            carry: String::with_capacity(max_carry),
            feed,
            // One step decodes `feed` bytes, each at most 3 bytes once decoded
            // (an invalid byte becomes U+FFFD), plus a held-back sequence it
            // completes, so the carry stays within `max_carry`.
            fold_at: max_carry.saturating_sub(3 * feed + 3).max(1),
            word_counted: false,
            graphemes_counted: 0,
            #[cfg(test)]
            peak: 0,
        }
    }

    /// Counts all of `reader` with a read buffer of `chunk_size` bytes.
    fn run<R: Read>(mut reader: R, chunk_size: usize, max_carry: usize) -> io::Result<Self> {
        let mut buf = vec![0; chunk_size.max(1)];
        let mut counter = Self::new(max_carry);
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            counter.consume(&buf[..n]);
            #[cfg(test)]
            counter.note_peak(buf.capacity());
        }
        counter.finish();
        #[cfg(test)]
        counter.note_peak(buf.capacity());
        Ok(counter)
    }

    #[cfg(test)]
    fn note_peak(&mut self, buf_capacity: usize) {
        self.peak = self.peak.max(buf_capacity + self.carry.capacity());
    }

    fn tally(&self) -> Tally {
        Tally {
            counts: self.counts,
            invalid_utf8: self.invalid_utf8,
        }
    }

    /// Counts one read's bytes and lines, then decodes and segments it in
    /// steps of `feed` bytes.
    fn consume(&mut self, data: &[u8]) {
        self.counts.bytes += data.len() as u64;
        self.counts.lines += data.iter().filter(|&&b| b == b'\n').count() as u64;
        for piece in data.chunks(self.feed) {
            self.decode(piece);
            self.step();
        }
    }

    /// Decodes what is still held back and counts everything left.
    fn finish(&mut self) {
        if self.pending_len > 0 {
            self.pending_len = 0;
            self.push_invalid();
        }
        let end = self.carry.len();
        self.count_graphemes(end);
        self.count_words(end);
        self.carry.clear();
    }

    /// Decodes `bytes` lossily onto the carry, holding back a trailing
    /// sequence that the next bytes may still complete.
    fn decode(&mut self, bytes: &[u8]) {
        let used = if self.pending_len > 0 {
            self.complete_pending(bytes)
        } else {
            0
        };
        let mut chunks = bytes[used..].utf8_chunks().peekable();
        while let Some(chunk) = chunks.next() {
            self.push_text(chunk.valid());
            let bad = chunk.invalid();
            if bad.is_empty() {
                continue;
            }
            if chunks.peek().is_none() && is_truncated(bad) {
                self.pending[..bad.len()].copy_from_slice(bad);
                self.pending_len = bad.len();
            } else {
                self.push_invalid();
            }
        }
    }

    /// Decodes the sequence the held-back bytes start, using the first bytes
    /// of `bytes`, and returns how many of them it used.
    fn complete_pending(&mut self, bytes: &[u8]) -> usize {
        let held = self.pending_len;
        let take = bytes.len().min(self.pending.len() - held);
        let mut joined = self.pending;
        joined[held..held + take].copy_from_slice(&bytes[..take]);
        let joined = &joined[..held + take];
        self.pending_len = 0;
        let error = match std::str::from_utf8(joined) {
            Ok(text) => {
                self.push_text(text);
                return take;
            }
            Err(error) => error,
        };
        match (error.valid_up_to(), error.error_len()) {
            // The held bytes are a valid prefix, so the first invalid sequence
            // covers at least all of them, exactly as a whole-input decode sees it.
            (0, Some(len)) => {
                self.push_invalid();
                len - held
            }
            // Still too short to decide: hold every byte for the next read.
            (0, None) => {
                self.pending[..joined.len()].copy_from_slice(joined);
                self.pending_len = joined.len();
                take
            }
            (valid, _) => {
                // `from_utf8` reported the first `valid` bytes as valid UTF-8.
                self.push_text(std::str::from_utf8(&joined[..valid]).unwrap_or_default());
                valid - held
            }
        }
    }

    fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let text = if self.at_start {
            self.at_start = false;
            text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text)
        } else {
            text
        };
        self.carry.push_str(text);
    }

    fn push_invalid(&mut self) {
        self.invalid_utf8 = true;
        self.push_text("\u{FFFD}");
    }

    /// Counts the part of the carry whose boundaries are settled, then folds
    /// the carry if it is still too long.
    fn step(&mut self) {
        let cut = self.settled_end();
        if cut > 0 {
            self.count_graphemes(cut);
            self.count_words(cut);
            self.carry.drain(..cut);
        }
        if self.carry.len() > self.fold_at {
            self.fold();
        }
    }

    /// The end of the settled part of the carry: the start of the
    /// third-to-last word segment, or of an earlier one, that is also a
    /// grapheme cluster boundary. Restarting segmentation there is exact,
    /// because both segmenters start afresh at every boundary.
    fn settled_end(&self) -> usize {
        let mut starts = [0; CUT_CANDIDATES];
        let mut seen = 0;
        for (start, _) in self.carry.split_word_bound_indices() {
            starts[seen % CUT_CANDIDATES] = start;
            seen += 1;
        }
        (KEEP_SEGMENTS..=seen.min(CUT_CANDIDATES))
            .map(|back| starts[(seen - back) % CUT_CANDIDATES])
            .find(|&start| start == 0 || is_grapheme_boundary(&self.carry, start))
            .unwrap_or(0)
    }

    /// Counts the grapheme clusters of `carry[..end]` not already counted.
    fn count_graphemes(&mut self, end: usize) {
        let clusters = self.carry[..end].graphemes(true).count();
        self.counts.chars += clusters.saturating_sub(self.graphemes_counted) as u64;
        self.graphemes_counted = self.graphemes_counted.saturating_sub(clusters);
    }

    /// Counts the words of `carry[..end]`, which ends at a word boundary,
    /// leaving out its first segment when that one is already counted.
    fn count_words(&mut self, end: usize) {
        let text = &self.carry[..end];
        let mut words = text.unicode_words().count();
        if self.word_counted && text.split_word_bounds().next().is_some_and(has_word) {
            words -= 1;
        }
        self.word_counted = false;
        self.counts.words += words as u64;
    }

    /// Counts everything in an over-long carry and replaces it with the short
    /// context the boundary rules still look at, so a token with no internal
    /// boundary cannot grow the carry.
    ///
    /// Every grapheme cluster is counted now, and the clusters of the kept
    /// context are marked counted: the boundaries after the context fall where
    /// they would after the full text. Words are counted up to the segment
    /// holding the last anchor character; that segment is counted once it
    /// holds a word and marked counted, and the text before the anchor is
    /// dropped, since word segmentation restarted at an anchor continues
    /// exactly as it would have.
    fn fold(&mut self) {
        let clusters = self.carry.graphemes(true).count();
        self.counts.chars += clusters.saturating_sub(self.graphemes_counted) as u64;
        if let Some(anchor) = last_anchor(&self.carry) {
            self.settle_words(anchor.clone());
            self.carry.drain(..anchor.start);
        }
        compress_runs(&mut self.carry);
        self.graphemes_counted = self.carry.graphemes(true).count();
    }

    /// Counts the words of the segments before the one holding `anchor`, then
    /// that segment if its text up to the anchor holds a word.
    ///
    /// Boundaries before an anchor are settled: the rules look ahead at most
    /// to the next character that is not Extend, Format or ZWJ.
    fn settle_words(&mut self, anchor: Range<usize>) {
        let start = self
            .carry
            .split_word_bound_indices()
            .map(|(i, _)| i)
            .take_while(|&i| i <= anchor.start)
            .last()
            .unwrap_or(0);
        if start > 0 {
            self.count_words(start);
        }
        if !self.word_counted && has_word(&self.carry[start..anchor.end]) {
            self.counts.words += 1;
            self.word_counted = true;
        }
    }
}

/// True when `bad` is the start of a UTF-8 sequence that more bytes could
/// still complete, rather than an invalid sequence.
fn is_truncated(bad: &[u8]) -> bool {
    matches!(std::str::from_utf8(bad), Err(e) if e.error_len().is_none())
}

fn is_grapheme_boundary(text: &str, offset: usize) -> bool {
    // The whole text is given, so the cursor never asks for more context; if
    // it did, answering "no boundary" would only keep more text carried.
    GraphemeCursor::new(offset, text.len(), true)
        .is_boundary(text, 0)
        .unwrap_or(false)
}

/// True when `text` holds an alphanumeric character, which makes the word
/// segment holding it a word.
fn has_word(text: &str) -> bool {
    text.unicode_words().next().is_some()
}

/// The last character of `text` at which word segmentation can restart in the
/// state it was in there (see `Class::anchor`).
fn last_anchor(text: &str) -> Option<Range<usize>> {
    let mut classes = ClassCache::default();
    text.char_indices()
        .rev()
        .find(|&(_, c)| classes.get(c).anchor)
        .map(|(i, c)| i..i + c.len_utf8())
}

/// Shortens every run of word-ignorable characters in `text` to the
/// characters of it the segmentation rules can still observe (see `Run`).
fn compress_runs(text: &mut String) {
    let mut classes = ClassCache::default();
    let mut run: Option<Run> = None;
    let mut end = text.len();
    while let Some(c) = text[..end].chars().next_back() {
        let start = end - c.len_utf8();
        let class = classes.get(c);
        if class.ignorable {
            run.get_or_insert_with(|| Run::new(end)).see(start, class);
        } else if let Some(done) = run.take() {
            done.shrink(text);
        }
        end = start;
    }
    if let Some(done) = run {
        done.shrink(text);
    }
}

/// One run of word-ignorable characters, scanned from its end, and the
/// characters of it that shortening keeps, in their order: its first (how a
/// segment that starts with it behaves), its last (WB3c and every pair rule
/// after it), its last alphanumeric (whether its segment is a word), the last
/// one before its last that is not Grapheme_Cluster_Break Extend (whether GB11
/// looks across it) and its last that is not Indic_Conjunct_Break Extend
/// (whether GB9c finds a linker in it). Word segmentation skips such a run
/// whatever its length, so only these can change a later boundary or count.
struct Run {
    end: usize,
    first: usize,
    last: Option<usize>,
    alnum: Option<usize>,
    not_extend: Option<usize>,
    not_conjunct_extend: Option<usize>,
}

impl Run {
    fn new(end: usize) -> Self {
        Self {
            end,
            first: end,
            last: None,
            alnum: None,
            not_extend: None,
            not_conjunct_extend: None,
        }
    }

    /// Notes the character starting at `start`, which precedes those seen so far.
    fn see(&mut self, start: usize, class: Class) {
        self.first = start;
        if self.last.is_none() {
            self.last = Some(start);
        } else if !class.extend {
            keep_latest(&mut self.not_extend, start);
        }
        if class.alnum {
            keep_latest(&mut self.alnum, start);
        }
        if !class.conjunct_extend {
            keep_latest(&mut self.not_conjunct_extend, start);
        }
    }

    /// Removes every character of the run from `text` except the kept ones.
    fn shrink(self, text: &mut String) {
        let mut kept = [
            self.last,
            self.alnum,
            self.not_extend,
            self.not_conjunct_extend,
        ]
        .map(|at| at.unwrap_or(self.first));
        kept.sort_unstable();
        let mut gap_end = self.end;
        for &start in kept.iter().rev().chain([&self.first]) {
            let char_end = start + text[start..].chars().next().map_or(0, char::len_utf8);
            if char_end < gap_end {
                text.drain(char_end..gap_end);
            }
            gap_end = gap_end.min(start);
        }
    }
}

/// Records `at` unless a later position is already recorded; runs are
/// scanned backwards, so the first one seen is the latest.
fn keep_latest(slot: &mut Option<usize>, at: usize) {
    if slot.is_none() {
        *slot = Some(at);
    }
}

/// How the segmentation rules treat one character. The segmenter's tables are
/// private, so each property is read by segmenting a short probe, which keeps
/// it in step with the counts.
#[derive(Clone, Copy)]
struct Class {
    /// Word_Break Extend, Format or ZWJ: skipped inside a word segment (WB4).
    ignorable: bool,
    /// A letter, digit, katakana, connector, space or emoji. Word segmentation
    /// started at one reaches the same state as it had after one inside a
    /// segment, since every rule that keeps going from there looks back only
    /// at that character.
    anchor: bool,
    /// Alphabetic or numeric: its word segment is a word.
    alnum: bool,
    /// Grapheme_Cluster_Break Extend, which GB11 looks back across.
    extend: bool,
    /// Indic_Conjunct_Break Extend, which GB9c looks back across.
    conjunct_extend: bool,
}

/// A combining character that is Indic_Conjunct_Break Linker (DEVANAGARI SIGN VIRAMA).
const LINKER: &str = "\u{94D}";
/// An Indic_Conjunct_Break Consonant (DEVANAGARI LETTER KA).
const CONSONANT: &str = "\u{915}";
/// An Extended_Pictographic character (THUMBS UP SIGN).
const PICTOGRAPH: &str = "\u{1F44D}";
/// ZERO WIDTH JOINER followed by an Extended_Pictographic character.
const JOINED_PICTOGRAPH: &str = "\u{200D}\u{1F44D}";

impl Class {
    fn of(c: char) -> Self {
        // `.` joins only the characters WB4 skips.
        let ignorable = one_segment(".", c);
        let anchor = !ignorable
            // `_` (WB13a, WB13b) joins letters, digits, katakana and itself.
            && (one_segment("_", c)
                // A space joins only another space (WB3d).
                || one_segment(" ", c)
                // A ZWJ joins only an Extended_Pictographic character (WB3c).
                || one_segment("\u{200D}", c));
        Self {
            ignorable,
            anchor,
            alnum: probe("", c, "", has_word),
            extend: ignorable
                && probe(PICTOGRAPH, c, JOINED_PICTOGRAPH, |s| {
                    s.graphemes(true).count() == 1
                }),
            conjunct_extend: ignorable && joins_consonant(LINKER, c) && !joins_consonant("a", c),
        }
    }
}

/// Remembers the class of the last character asked about, since runs often
/// repeat one character.
#[derive(Default)]
struct ClassCache {
    last: Option<(char, Class)>,
}

impl ClassCache {
    fn get(&mut self, c: char) -> Class {
        match self.last {
            Some((seen, class)) if seen == c => class,
            _ => {
                let class = Class::of(c);
                self.last = Some((c, class));
                class
            }
        }
    }
}

/// True when `prefix` followed by `c` is a single word segment.
fn one_segment(prefix: &str, c: char) -> bool {
    probe(prefix, c, "", |s| s.split_word_bounds().nth(1).is_none())
}

/// True when no grapheme cluster boundary falls between `prefix` + `c` and a
/// following consonant (GB9c).
fn joins_consonant(prefix: &str, c: char) -> bool {
    probe(prefix, c, CONSONANT, |s| {
        !is_grapheme_boundary(s, s.len() - CONSONANT.len())
    })
}

/// Hands `prefix` + `c` + `suffix`, joined in a stack buffer, to `check`.
fn probe<T>(prefix: &str, c: char, suffix: &str, check: impl FnOnce(&str) -> T) -> T {
    let mut utf8 = [0; 4];
    let mut buf = [0; 16];
    let mut len = 0;
    for part in [prefix, &*c.encode_utf8(&mut utf8), suffix] {
        buf[len..len + part.len()].copy_from_slice(part.as_bytes());
        len += part.len();
    }
    // Whole UTF-8 strings joined end to end are valid UTF-8.
    check(std::str::from_utf8(&buf[..len]).unwrap_or_default())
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

    /// The UTF-8 byte order mark, as `count_linewise` strips it.
    const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

    /// The line-at-a-time counter tally shipped before chunked counting, kept
    /// unchanged as the reference the chunked counter must match.
    fn count_linewise<R: BufRead>(mut reader: R) -> io::Result<Tally> {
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

    /// A carry cap small enough that nearly every step folds the carry.
    const TINY_CARRY: usize = 16;

    /// Inputs whose grapheme clusters and words straddle chunk edges, and
    /// shapes the fold must keep exact: long runs of marks, a `'` or `.`
    /// waiting on the next letter or digit, GB9c and GB11 across marks.
    fn edge_fixtures() -> Vec<Vec<u8>> {
        let marks = |n: usize| "\u{301}".repeat(n);
        let text = [
            "e\u{301}\n".to_owned(),
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466} x".to_owned(),
            "\u{1F1EF}\u{1F1F5}".to_owned(),
            "\u{1F1EF}\u{1F1F5}\u{1F1FA} \u{1F1EF}".to_owned(),
            "a b\r\nc\r\n\r\r\n".to_owned(),
            "can't stop".to_owned(),
            "pi 3.14 and 3.".to_owned(),
            "a.b x_y".to_owned(),
            "wasn't 1,000.5 or 1,000.".to_owned(),
            "\u{1100}\u{1161}\u{11A8}\u{1100}\u{1100}".to_owned(),
            "hi \u{FEFF}there".to_owned(),
            format!("a{} b{}", marks(30), marks(3)),
            format!("can'{}t can'{}. 3.{}1", marks(9), marks(9), marks(9)),
            format!("{}\u{1F44D} x", "\u{1F44D}\u{200D}".repeat(6)),
            "abcdefghijklmnopqrstuvwxyz0123456789".to_owned(),
            format!(
                "\u{915}\u{94D}\u{937} \u{915}\u{94D}{}\u{915} \u{915}\u{200C}\u{915}",
                marks(9)
            ),
            format!(
                "\u{1F44D}{}\u{200D}\u{1F44D} \u{1F44D}\u{200D}{}\u{200D}\u{1F44D}",
                marks(9),
                marks(3)
            ),
            // The character that decides GB9c, GB11 or word-ness sits inside a
            // run of marks, neither first nor last.
            format!("\u{915}\u{301}\u{94D}{}\u{915}", marks(9)),
            format!("\u{915}\u{94D}\u{200C}{}\u{915}", marks(9)),
            format!("\u{1F44D}\u{301}\u{200D}{}\u{200D}\u{1F44D}", marks(9)),
            format!("\u{1F44D}\u{301}\u{93E}{}\u{200D}\u{1F44D}", marks(9)),
            format!("x !\u{301}\u{5B0}{} y", marks(9)),
            " \u{600}a \u{600}\u{600}1".to_owned(),
            "  \u{301}  \t x".to_owned(),
            "a\u{AD}\u{AD}\u{AD}\u{AD}b".to_owned(),
            "\u{5D0}\"\u{5D1} \u{5D0}' \u{5D0}\" \u{5D0}'\u{5D1}".to_owned(),
            "\u{30A2}\u{30A4}\u{30A6}_ok".to_owned(),
            format!("{}start \n\u{200D}{}x", marks(5), marks(5)),
            "\u{E2A}\u{E27}\u{E31}\u{E2A}\u{E14}\u{E35}".to_owned(),
        ];
        let mut inputs: Vec<Vec<u8>> = text.iter().map(|s| s.as_bytes().to_vec()).collect();
        inputs.push(b"\xE2\x82\xFFa\xE2\x82\xAC\xE2\x82 \xF0\x9F\x98".to_vec());
        inputs.push(b"\xF0\x80x\xED\xA0\x80y\xC3".to_vec());
        inputs.push(b"\xEF\xBB\xBFhi\n".to_vec());
        inputs.push(b"\xEF\xBB".to_vec());
        inputs
    }

    /// A cluster or word split across a chunk edge is miscounted with no
    /// visible error, so every fixture is counted at every chunk size, with the
    /// default carry cap and with one so small the carry is folded at nearly
    /// every step, and must match the line-wise counter exactly.
    #[test]
    fn chunked_matches_linewise_all_chunk_sizes() {
        for input in edge_fixtures() {
            let label = String::from_utf8_lossy(&input);
            let want = count_linewise(Cursor::new(&input)).unwrap();
            for chunk in 1..=input.len() {
                let got = count_chunked(Cursor::new(&input), chunk).unwrap();
                assert_eq!(got, want, "{label:?} chunk {chunk}");
                let folded = Counter::run(Cursor::new(&input), chunk, TINY_CARRY).unwrap();
                assert_eq!(folded.tally(), want, "{label:?} chunk {chunk} folded");
            }
        }
    }

    /// Returns `data` in reads that stop at `split`, then run to the end.
    struct SplitReader<'a> {
        data: &'a [u8],
        split: usize,
        pos: usize,
    }

    impl Read for SplitReader<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let stop = if self.pos < self.split {
                self.split
            } else {
                self.data.len()
            };
            let n = out.len().min(stop - self.pos);
            out[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    /// A read that ends mid-sequence or mid-cluster must count as if it had
    /// not, whatever the offset: the failure would be silent.
    #[test]
    fn split_at_every_offset() {
        let input = [
            "e\u{301}\u{301} \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} \u{1F1EF}\u{1F1F5}\r\n"
                .as_bytes(),
            b"can't 3.14 \xFF ",
            "\u{1D11E}x\n".as_bytes(),
        ]
        .concat();
        let want = count_linewise(Cursor::new(&input)).unwrap();
        for split in 0..=input.len() {
            for chunk in [5, input.len()] {
                let reader = SplitReader {
                    data: &input,
                    split,
                    pos: 0,
                };
                assert_eq!(
                    count_chunked(reader, chunk).unwrap(),
                    want,
                    "split {split} chunk {chunk}"
                );
            }
        }
    }

    /// Yields `head`, then `unit` repeated `count` times, without a prebuilt buffer.
    struct Repeat {
        head: &'static [u8],
        unit: &'static [u8],
        count: u64,
        pos: u64,
    }

    impl Read for Repeat {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let head = self.head.len() as u64;
            let unit = self.unit.len() as u64;
            let left = head + unit * self.count - self.pos;
            let n = out.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            for (slot, at) in out[..n].iter_mut().zip(self.pos..) {
                *slot = if at < head {
                    self.head[at as usize]
                } else {
                    self.unit[((at - head) % unit) as usize]
                };
            }
            self.pos += n as u64;
            Ok(n)
        }
    }

    /// Counts `reader` with the shipped chunk size and carry cap, asserting
    /// the read buffer plus carry never grew past them.
    fn count_bounded(reader: Repeat) -> Counts {
        let counter = Counter::run(reader, CHUNK_SIZE, MAX_CARRY).unwrap();
        assert!(
            counter.peak <= CHUNK_SIZE + MAX_CARRY,
            "peak {} over {}",
            counter.peak,
            CHUNK_SIZE + MAX_CARRY
        );
        counter.tally().counts
    }

    /// Memory that grows with a newline-free input is invisible until an
    /// input is large enough to exhaust it.
    #[test]
    fn no_newline_64mib_words() {
        let units = 16 * 1024 * 1024;
        let c = count_bounded(Repeat {
            head: b"",
            unit: b"abc ",
            count: units,
            pos: 0,
        });
        assert_eq!(
            (c.lines, c.words, c.chars, c.bytes),
            (0, units, 4 * units, 4 * units)
        );
    }

    /// A token with no internal boundary forces the fold, which must neither
    /// drop nor double-count it while keeping memory flat.
    #[test]
    fn huge_tokens_bounded() {
        let letters = count_bounded(Repeat {
            head: b"",
            unit: b"a",
            count: 8 * 1024 * 1024,
            pos: 0,
        });
        assert_eq!(
            (letters.lines, letters.words, letters.chars, letters.bytes),
            (0, 1, 8_388_608, 8_388_608)
        );
        let marks = count_bounded(Repeat {
            head: b"a",
            unit: "\u{301}".as_bytes(),
            count: 512 * 1024,
            pos: 0,
        });
        assert_eq!(
            (marks.lines, marks.words, marks.chars, marks.bytes),
            (0, 1, 1, 1 + 1024 * 1024)
        );
    }
}
