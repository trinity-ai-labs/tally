# tally

tally counts lines, words and characters like `wc`, but Unicode-aware. It is a single Rust crate with a library target and a binary target, licensed MIT OR Apache-2.0.

The library (`src/lib.rs`) exports:

- `count(reader: impl BufRead) -> io::Result<Tally>`: streams the input one line at a time with a reused buffer, so memory stays flat.
- `Tally { counts: Counts, invalid_utf8: bool }`.
- `Counts { lines, words, chars, bytes }` (all `u64`), which supports `+=`.

Lines are `\n`-terminated, words follow UAX #29, characters are extended grapheme clusters (line terminators included), and bytes are the exact bytes read. A leading UTF-8 byte order mark counts as bytes only. Invalid UTF-8 is decoded lossily and flagged in `invalid_utf8`. The binary (`src/main.rs`) has no counting behaviour yet.

## Develop

```
cargo build
cargo test
cargo fmt --check && cargo clippy -- -D warnings
```

Library tests are run with `cargo test --lib`. Documentation for contributors starts at `.trinity/docs/index.md`.
