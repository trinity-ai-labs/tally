# CLI

The binary ([`src/main.rs`](../../../../src/main.rs)) turns operands into counts and output; counting itself stays in the [library](library.md).

- Operands are files, or `-` for standard input; with none, standard input is read.
- A file that cannot be read is reported on stderr as `tally: <name>: <reason>`, the other inputs are still counted, and the total covers the successes.
- Two or more operands print a `total` row with one shared column width, unless `--no-total` is given.
- `--no-total` omits the `total` row from text output. The column width is computed from the rows that are printed, so the remaining rows stay aligned. `--json` ignores the flag and keeps its `total`. A single operand or standard input never prints a total.
- `--sort KEY` (`lines`, `words`, `bytes`, `name`) stable-sorts the counted rows before rendering, so text and `--json` share one order: numeric keys largest first, `name` in code point order (case-sensitive, implicit stdin as `-`). Ties keep operand order, the `total` row stays last, and failed inputs follow all counted rows in operand order. `--sort bytes` adds no column. Other values exit 2.
- `--json` prints one line with `files` and `total`; a failed file appears with `error`; `bytes` appears only with `--bytes`.
- Exit codes: `0` all counted, `1` an input or the output failed, `2` usage error.
- End-to-end behaviour is covered by `tests/cli.rs`, run with `cargo test --test cli`.
