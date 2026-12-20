# Changelog

## 0.3.0 - 2026-12-20

### New

#### Sort the per-file rows

`--sort KEY` lets you choose the order of tally's per-file rows. Use `lines`, `words` or `bytes` to put the largest files first, or `name` for an alphabetical list. Without the flag, rows stay in the order you listed the files.

```
tally --sort lines a.txt h.txt
```

Files that tie keep the order you gave them, and the `total` row stays last. You can combine `--sort` with `--no-total` to get only the sorted rows. Sorting by `bytes` does not add a bytes column, so pass `--bytes` as well if you want to see the numbers.

Name sorting is case-sensitive and goes by code point, so `B.txt` comes before `a.txt`, and `é.txt` comes after both.

#### The same order in JSON

With `--json`, the `files` array follows the order you asked for, so scripts don't have to sort it themselves. When you use `--sort`, any inputs that could not be read come after the counted ones, in the order you listed them.

#### Accepted values

Keys must be lowercase and one of the four above. Anything else, such as `--sort chars`, `--sort LINES` or `--sort` with no key, is a usage error and exits with code 2.

## 0.2.0 - 2026-12-20

### New

**Per-file counts without the total row.** Pass `--no-total` when counting two or more files and `tally` prints only the per-file rows, so you no longer have to strip the `total` line before piping the output elsewhere.

```sh
tally --no-total a.txt h.txt
```

The remaining rows stay aligned, with column widths set by the rows that print, so a large hidden total never adds extra padding. The flag also works with `--bytes`.

Only the total row goes away. A file that can't be read is still reported on stderr, and `tally` still exits with status `1`. Output for a single file or standard input is the same with or without the flag, since neither prints a total.

`--json` ignores `--no-total`: JSON output keeps its `total` field, so anything that parses it is unaffected.

## 0.1.4 - 2026-12-18

### No user-facing changes

This release changes nothing in how tally behaves. Your commands, output and exit codes stay the same.

### Under the hood

The only change is a new automated test for file names that contain a backslash and a colon. On Unix systems, tally already counts a file named `a\b:c.txt` and prints that name exactly as it is. The test now guards that behavior, so a later change that escapes, splits or rewrites such a name will fail the test.

## 0.1.3 - 2026-12-18

### No user-facing changes

This release adds one automated test and leaves tally itself unchanged, so its commands, counts and output are the same as before.

The new test covers files whose names differ only by case. When you pass both `Readme.md` and `README.md`, tally counts each one, lists it on its own line under the name you gave, and includes both in the total. The test guards against a later change that merges the two names and miscounts without showing an error. It skips itself on case-insensitive filesystems, where the two names refer to a single file.

## 0.1.2 - 2026-12-18

### No user-facing changes

This release changes one test and nothing in `tally` itself. Commands, options and output are the same as before, so there is nothing to adjust when you upgrade.

The test for `tally --version` now requires the exact output: the name `tally`, a space, the version number and a newline. Previously, any output that contained the version number passed. If you have scripts that read the version line, an accidental change to its format will now fail the test suite.

## 0.1.1 - 2026-12-18

### Improved

#### Memory use no longer depends on line length

`tally` now reads its input in fixed 64 KiB chunks instead of one line at a time. Before, a file with no newlines, or one very long line, was held in memory whole. Now memory stays flat whatever the input looks like: minified JSON, a single-line log dump, or megabytes of binary-ish text piped through stdin all count in a small, fixed footprint.

#### Counts stay exactly the same

Line, word, character and byte totals match what earlier versions reported. That includes cases where a word, an emoji sequence, a flag, a combining accent or a multi-byte UTF-8 character falls across a chunk boundary. Contractions like `can't` and numbers like `3.14` are still one word each. A leading byte order mark still counts as bytes only. Invalid UTF-8 is still decoded with one replacement character per bad sequence and still flagged. Even a single unbroken token, such as megabytes of letters or a long run of combining marks after one base character, is counted exactly without being buffered.

### For library users

The signature of `count(reader: impl BufRead) -> io::Result<Tally>` has not changed, and neither have `Tally` and `Counts`. Only its memory behavior is different: memory is now limited to the chunk size plus a small, capped carry of text whose boundaries are still undecided, instead of the longest line. The README and the crate docs now describe this.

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
