# tally

tally is a single-crate Rust CLI that counts lines, words and characters like `wc`, but Unicode-aware. The crate has a library target ([`src/lib.rs`](../../src/lib.rs)) and a binary target ([`src/main.rs`](../../src/main.rs)).

## Rules for every change

- `src/lib.rs` is pure counting: no printing, no file opening, no process exit.
- `src/main.rs` owns argument parsing, opening inputs, errors, exit codes and output rendering.
- Code passes `cargo fmt --check` and `cargo clippy -- -D warnings`; `too_many_lines` and `cognitive_complexity` are warned on in `Cargo.toml`.
- Tests: [Tests](rules/tests.md).
- Command-line behaviour: [CLI](tech-guide/counting/cli.md).
- Counting behaviour: [Counting library](tech-guide/counting/library.md).

## Commands

- `cargo build`
- `cargo test`
- `cargo fmt --check && cargo clippy -- -D warnings`
- Pull requests run the `Checks` workflow (`.github/workflows/checks.yml`): `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test`, the same commands as above.
