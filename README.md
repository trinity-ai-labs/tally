# tally

tally counts lines, words and characters like `wc`, but Unicode-aware. It is a single Rust crate with a library target and a binary target, licensed MIT OR Apache-2.0.

The crate is currently a scaffold: `src/lib.rs` and `src/main.rs` hold one placeholder line each, so the library exports nothing yet and the binary has no counting behaviour. The layout is in place for the counting library and the command-line front end to be added.

## Develop

```
cargo build
cargo test
cargo fmt --check && cargo clippy -- -D warnings
```

All three commands pass on the scaffold. Documentation for contributors starts at `.trinity/docs/index.md`.
