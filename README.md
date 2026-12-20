# tally

tally counts lines, words and characters like `wc`, but Unicode-aware. It is a single Rust crate with a library target and a binary target, licensed MIT OR Apache-2.0.

## What it counts

- **lines**: `\n` terminators, as `wc -l` does.
- **words**: Unicode word boundaries (UAX #29). This differs from `wc -w`: CJK ideographs each count as a word, and runs of punctuation alone are not words.
- **chars**: extended grapheme clusters, so a ZWJ emoji family or a flag counts as 1.
- **bytes**: the exact bytes read; shown only with `--bytes`.

Invalid UTF-8 is decoded lossily (invalid bytes become U+FFFD), one warning line per input goes to stderr, and the exit status is unaffected. A leading UTF-8 byte order mark counts as bytes only.

## Install

```
cargo install --path .
```

## Usage

```
tally h.txt                 # 1 2 12 h.txt
tally a.txt h.txt           # one row per file, then a total row
cat h.txt | tally           # reads standard input: 1 2 12
tally a.txt -               # `-` reads standard input among the files
tally --bytes h.txt         # adds a bytes column
tally --json a.txt h.txt    # {"files":[...],"total":{...}} on one line
tally --no-total a.txt h.txt   # rows only, no total row
tally --sort lines a.txt h.txt   # largest first
tally --version
```

With two or more operands the numbers share one column width and a `total` row follows. A file that cannot be read (missing, a directory, unreadable) is reported on stderr as `tally: <name>: <reason>`, the remaining inputs are still counted, and the total covers the inputs that succeeded. In `--json` output such a file appears as `{"name":...,"error":...}`; `bytes` appears only with `--bytes`.

`--no-total` leaves the `total` row out of text output; the columns stay aligned from the rows that print. `--json` ignores it and keeps its `total`.

`--sort KEY` orders the per-file rows by `lines`, `words`, `bytes` (all largest first) or `name` (code point order, case-sensitive). Ties keep operand order, the `total` row stays last, `--no-total` still applies, and `--sort bytes` adds no bytes column (use `--bytes`). In `--json`, inputs that failed come after the counted ones, in operand order.

## Exit codes

- `0`: every input was counted.
- `1`: at least one input could not be read, or output could not be written.
- `2`: usage error (for example an unknown flag).

## Library

The library (`src/lib.rs`) exports:

- `count(reader: impl BufRead) -> io::Result<Tally>`: streams the input in fixed-size chunks, carrying only the text whose boundaries are still undecided into the next chunk, so memory is bounded by the chunk size plus the carry cap whatever the line length. A token with no internal boundary (megabytes of letters, or of combining marks after one base) is still counted exactly.
- `Tally { counts: Counts, invalid_utf8: bool }`.
- `Counts { lines, words, chars, bytes }` (all `u64`), which supports `+=`.

## Develop

```
cargo build
cargo test
cargo fmt --check && cargo clippy -- -D warnings
```

Library tests are run with `cargo test --lib`, the binary's end-to-end checks with `cargo test --test cli`. Documentation for contributors starts at `.trinity/docs/index.md`.
