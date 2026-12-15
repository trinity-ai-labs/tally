# Changelog

## 0.1.0 - 2026-12-15

### Highlights

This is the first release of **tally**, a command-line counter like `wc` that understands Unicode.

#### Counting that matches what you see

tally reports lines (`\n` terminators, as `wc -l` counts them), words and characters. Words follow Unicode word boundaries (UAX #29): each CJK ideograph is a word, and punctuation on its own is not. Characters are grapheme clusters, so an emoji family, a flag or a combining-mark letter counts as one. Pass `--bytes` to add the exact byte count. Input is streamed line by line, so memory use grows with the longest line, not the file size.

#### Built for the shell

Count files, standard input, or both (`-` reads stdin among the files). With two or more inputs you get aligned columns and a `total` row. `--json` emits one JSON object per run, with failed inputs listed as `{"name":...,"error":...}`.

An input that can't be read is reported on stderr as `tally: <name>: <reason>`, and the rest are still counted. File names that aren't valid UTF-8 are accepted. Invalid UTF-8 inside a file is decoded lossily and gets one warning line on stderr. A leading byte order mark counts toward bytes only.

Exit codes are `0` (everything was counted), `1` (an input couldn't be read or output couldn't be written) and `2` (usage error).

#### Library and project

The counting core is available as a Rust library: `count(reader)` returns an `io::Result<Tally>`, where `Tally` holds `Counts { lines, words, chars, bytes }` plus an `invalid_utf8` flag. tally is dual-licensed MIT OR Apache-2.0. Every pull request is now checked for formatting, clippy lints and tests before merge.
