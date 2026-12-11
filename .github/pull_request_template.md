## What and why

<!-- What changes for the user or the code, and why. Link issues and related PRs. -->

## How it was verified

<!-- Commands run and on which OS, what you tried by hand, what you did not verify. -->

## Checklist

- [ ] Base branch is the current integration branch (see "Before you build anything" in AGENTS.md)
- [ ] Checked open PRs and remote branches for existing or in-flight work on this
- [ ] Tests added or updated, each failing without this change (or why no test: …)
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked` pass locally
- [ ] Windows CI run for the head commit: <!-- link -->
- [ ] UI changes: screenshots attached, taken with `FAKEMAN_DB` pointing at a scratch database (or no UI change)
- [ ] Schema changes: new migration appended, no shipped migration edited, upgrade test added (or no schema change)
- [ ] `docs/PLAN.md` / `README.md` updated if behaviour or commands changed
