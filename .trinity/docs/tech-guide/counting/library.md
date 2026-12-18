# Counting library

`count` in [`src/lib.rs`](../../../../src/lib.rs) reads a `BufRead` in fixed `CHUNK_SIZE` (64 KiB) reads into one buffer allocated once, and returns a `Tally`.

- Lines are counted from `\n` bytes; an unterminated last line adds words and chars but no line.
- `bytes` is the exact number of bytes read, BOM included.
- A BOM at the start of the input counts as bytes only.
- A multi-byte UTF-8 sequence cut by a chunk edge is held back and decoded with the next chunk. Invalid UTF-8 is decoded lossily at the same points as before and sets `Tally::invalid_utf8`.
- `chars` counts grapheme clusters, `words` counts `unicode_words`.
- Text whose grapheme or word boundaries are still undecided stays in a carry of at most `MAX_CARRY` (8 KiB). Once the carry passes the cap, its settled counts are folded into the totals, and a flag keeps the still-open word from being counted twice.
- A reader error is returned unchanged.
- `Counts` implements `AddAssign`, for summing totals across inputs.
- Memory is bounded by the chunk size plus the carry cap whatever the line length, and a token with no internal boundary is still counted exactly.

Fixture rows in the `tests` module pin the tricky cases (ZWJ sequences, flags, combining marks, Hangul jamo, CRLF, BOM, invalid bytes). The `count_linewise` oracle counts the same inputs line by line, and the chunked counter is checked against it.
