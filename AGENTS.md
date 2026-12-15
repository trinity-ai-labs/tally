<!-- TRINITY-MANAGED-START -->

## Documentation

`tally` is a repo of the tally project, and its root is a package (tally). Trinity generates this section from the project packages and rewrites it whenever they change, so write your own notes outside it.

Its documentation starts at [`.trinity/docs/index.md`](.trinity/docs/index.md), which links every page in these `.trinity/docs/` families:

- `rules/<topic>.md`: the rules every change in the package follows
- `tech-guide/<section>/<chapter>.md`: how the code works

<!-- TRINITY-MANAGED-END -->

## Layering

- `src/lib.rs` is pure counting with no I/O policy: no printing, no file opening, no process exit.
- `src/main.rs` owns argument parsing, opening inputs, errors, exit codes and output rendering.
