# Tests

Which tests are committed is decided by `def:valuable-test` in `trinity-app-test` (`references/defs.md`); everything else is checked by hand and recorded in the hand-back.

The table below has one row per area. `must be right` names what in the area must never be wrong, `test type` the kind of test that guards it, `checked by hand` whether a person looks at it instead of a test, and `probe tool` the quick command that answers "does this act like it says?", or `none` with the reason. An area without a row has no test type yet, and its owner adds one before writing a test there.

A test command runs against the services the build declares in `.trinity/structure.json`, which Trinity brings up beforehand with their connection env (such as `DATABASE_URL`) set, so a test command never starts Docker itself. Starting the services is a separate script that a developer runs by hand (a script of its own, or part of the dev script) and a test command never chains. The integration suite is its own command that runs the suite and nothing else, and the build records it as `integration` in its gate config so the gates run it.

| area | must be right | test type | checked by hand | probe tool |
| --- | --- | --- | --- | --- |
