# Counting library

`count` in [`src/lib.rs`](../../../../src/lib.rs) reads a `BufRead` with `read_until(b'\n')` into one reused buffer and returns a `Tally`.

- A line is counted when the chunk ends in `\n`; an unterminated last line adds words and chars but no line.
- `bytes` is the exact number of bytes read, BOM included.
- A BOM at the start of the first chunk is skipped for words and chars only.
- Chunks are decoded with `String::from_utf8_lossy`; a lossy decode sets `Tally::invalid_utf8`.
- `chars` counts grapheme clusters, `words` counts `unicode_words`.
- A reader error is returned unchanged.
- `Counts` implements `AddAssign`, for summing totals across inputs.
- Memory is bounded by the longest line: an input with no newlines is buffered whole.

Fixture rows in the `tests` module pin the tricky cases (ZWJ sequences, flags, combining marks, Hangul jamo, CRLF, BOM, invalid bytes).
