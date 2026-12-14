## What changed

<!-- What this does and why. Link the issue if there is one. -->

## How it was tested

<!-- What you ran and what you saw. Say if it was tested as administrator, and on which Windows version. -->

## Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy -p shiftesc --all-targets -- -D warnings` passes
- [ ] `cargo test -p shiftesc` passes
- [ ] `tsc --noEmit`, `test` and `format:check` pass in `apps/monitor`
- [ ] Anything that deletes, ends a process or changes a service asks first in the UI, and has a test that runs on a temp folder
- [ ] `CHANGELOG.md` is updated if a user would notice the change
