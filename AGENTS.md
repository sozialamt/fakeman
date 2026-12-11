# AGENTS.md

Rules for anyone changing fakeman, human or AI. Read all of it before you start. Humans: see also [CONTRIBUTING.md](CONTRIBUTING.md).

fakeman is a desktop API client ("Postman with fake data") in Rust with GPUI. **Windows is the target platform**; macOS is kept buildable; Linux is unsupported. Architecture and feature specs live in [docs/PLAN.md](docs/PLAN.md), user-facing docs in [README.md](README.md).

## Project map

Cargo workspace, three crates. `default-members` is only `fakeman-app`, so always pass `--workspace` or `-p <crate>`.

| Crate | What lives there |
| --- | --- |
| `crates/fakeman-core` | Headless domain logic. `model.rs` (`Endpoint`, `Method`, `Field`, `Header`), `generators/` (catalog in `catalog.rs`, text templates in `template.rs`), `body.rs` (`build_body`, `encode_body`, `content_type`, query building), `runner.rs` (tokio + reqwest, `RunEvent` stream), `curl.rs` (cURL parser), `locale.rs`, `rng.rs` (`GenContext`). Integration tests in `tests/` (`runner.rs` uses wiremock, `curl.rs`). Debug CLI: `examples/send.rs`. |
| `crates/fakeman-store` | SQLite via rusqlite. `lib.rs` (`Store`, `MIGRATION_STEPS`), `records.rs` (plain records), `migrations/NNNN_*.sql`, tests in `tests/store.rs` and `tests/migrations.rs` (upgrade matrix over `tests/fixtures/schema/vN.sql`). Does **not** depend on `fakeman-core`. |
| `crates/fakeman-app` | The GPUI binary `fakeman`. `main.rs` (`FAKEMAN_DB`, window, actions), `startup.rs` (opening the database at launch, with its tests), `state.rs` (`AppState`, autosave), `mapping.rs` (store records ↔ core types), `editor.rs` (field table, generator picker), `response.rs` (sending, response panel), `json_view.rs`, `import.rs` (cURL dialog), `transfer.rs` (JSON import/export format), `prefs.rs` (`settings.json`), `theme.rs` (all design tokens), `assets.rs`, `build.rs` (Windows icon). |

GPUI comes only through `gpui-kit`, pinned to a git rev in the root `Cargo.toml`. Never add a direct GPUI dependency; bump the rev deliberately and on its own.

## Before you build anything: check existing work

Yesterday's failure: a feature was rebuilt on a stale `main` that the open stack had already shipped. Before writing code:

1. `git fetch origin` and list open PRs: `gh pr list -R sozialamt/fakeman --state open`.
2. Look at remote branches (`git branch -r --sort=-committerdate`) and search the open diffs and `docs/PLAN.md` for your feature.
3. If the work exists or is in flight, build on it or report the overlap. Do not re-implement it.

**Integration branch: `main`.** Branch from an up-to-date `origin/main` and open PRs against it. The old stack branches (`capy/templates` and the `capy/phase-*` branches) have landed in `main` and are retired: do not base new work on them. If you build on someone's open PR instead, base your branch on that PR's branch and say so in the PR.

Branch names: `capy/<topic>` for agent work, any short descriptive name otherwise. One feature or fix per PR. Never merge PRs; the maintainer merges.

## Commands

The Rust version is pinned in `rust-toolchain.toml` (1.98, also `rust-version` in `Cargo.toml`); rustup picks it up locally and CI installs it with `rustup toolchain install`. 1.97 and older fail to build `gpui-pre-macos` (`E0658`, `result_option_map_or_default`). Change the pin only on purpose, in its own PR, and keep the file, `rust-version` and README in step.

Run from the repo root. These are exactly what CI runs:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build -p fakeman-app --locked
```

Other useful ones:

```sh
cargo fmt --all                                      # fix formatting (rustfmt.toml: max_width 100)
cargo test -p fakeman-core --test runner <name>      # one integration test
cargo test -p fakeman-store                          # one crate
cargo run -p fakeman-app                             # the app (see "UI changes" for FAKEMAN_DB)
cargo run -p fakeman-core --example send -- crates/fakeman-core/examples/endpoint.json
```

Workspace lints: `unsafe_code` is forbidden, `dbg!` and `todo!` are denied, and clippy runs with `-D warnings`. Fix warnings; do not add `#[allow]` to silence them without a stated reason.

## CI

CI (`.github/workflows/ci.yml`) runs on every push to `main` and on every pull request: `fmt` (Ubuntu), then `clippy` and `test` (tests plus the app build) on `windows-latest`. Pull requests also run `tests-touched` (`.github/workflows/tests-touched.yml`), which fails when `crates/*/src/` changes without any test change; the `no-tests-needed` label is the escape hatch, and the PR must say why. These checks are required; a PR is not mergeable while they fail. macOS runs clippy, tests and the build when opted in. To run CI by hand on a branch (for example on macOS), see "CI" in [README.md](README.md): `gh workflow run ci.yml -R sozialamt/fakeman --ref <branch>`.

Local runs on macOS do not prove Windows works. Link the Windows CI run for your head commit in the PR.

## Definition of done

- A behaviour change ships with a test that fails without the change.
- Every bug fix ships with a regression test that reproduces the bug.
- fmt, clippy (`-D warnings`) and `cargo test --workspace` pass locally, and Windows CI is green on the head commit.
- No "probably a flake". A test that fails intermittently is either fixed (find the cause: timing tolerance, ordering, shared state) or reported as a bug with the failing output and the run link. Never rerun until green and move on, and never weaken, `#[ignore]` or delete a test to get green.
- `docs/PLAN.md` and `README.md` are updated when behaviour, data format or commands change.
- The PR description says what was verified and how: commands run, on which OS, CI run link, and screenshots for UI changes. Fill in [the PR template](.github/pull_request_template.md). Do not claim anything you did not run.

## Invariants

Breaking one of these is a bug even if every test passes.

**Database and migrations**
- Migrations are append-only. To change the schema, add `crates/fakeman-store/migrations/NNNN_<what>.sql` with the next number and append it to `MIGRATION_STEPS` in `crates/fakeman-store/src/lib.rs`. Never edit, renumber, reorder or delete a migration that has shipped. A migration has shipped once it is on any pushed branch someone may have run against a real database.
- Before numbering a migration, check open PRs for one that already takes that number.
- Every migration comes with an upgrade fixture: add `crates/fakeman-store/tests/fixtures/schema/vN.sql` with representative rows for the new version. `tests/migrations.rs` upgrades every fixture to the latest schema and fails until the fixture exists.
- The user's database may be at a newer schema than the build (they run other branches). `Store` refuses it with a "newer fakeman" error and leaves the file untouched; that must surface as an error in the window, never a crash.
- Generator keys (`person.firstName`) are stored in the database and are a public contract: never rename one, only deprecate. Unknown keys load as `Unknown generator (<key>)`; unknown parameters are ignored; an unknown method name loads as POST.
- `fakeman-store` keeps its own records and never depends on `fakeman-core`; mapping lives in `fakeman-app/src/mapping.rs`.

**Startup never panics**
- The app must start whatever is on disk: missing, corrupt, locked or newer-schema database, broken `settings.json`, odd `FAKEMAN_DB` values. Errors are shown in the window (see `startup.rs` and its tests); the app falls back to an in-memory database and says changes will not be saved.
- No `unwrap`, `expect` or `panic!` on any path that touches user data, files or the environment during startup. Release builds use `windows_subsystem = "windows"`, so there is no console: a panic is a silent crash the user cannot report.

**Never touch the user's real database**
- The real data lives in `%APPDATA%\fakeman\fakeman.db` (macOS: `~/Library/Application Support/fakeman/fakeman.db`), with `settings.json` beside it. Never open, copy, migrate or delete it.
- Tests use `Store::open_in_memory()` or a `tempfile` directory. Never call `Store::open_default()` from tests, examples or scripts.
- To run the app, set `FAKEMAN_DB` to a scratch file; `settings.json` is then kept next to that file.

**Requests and bodies**
- Fakeman encodes bodies itself (`encode_body` in `body.rs`) and sets `Content-Type` via `content_type`. Do not use reqwest's `.json()`/`.form()` or enable its `json`/`form` features: the payload shown in the run log must be exactly the bytes sent.
- Multipart forms and file uploads are permanently out of scope. Do not build them; the cURL importer rejects them.
- Body formats are JSON and form-urlencoded only. Dotted names nest in JSON and stay literal in forms. There are no arrays.
- Requests in a batch are sent one at a time; there is no concurrency setting.
- The cURL importer parses commands and never executes them.

**UI and platform**
- All colours, sizes, spacing and method colours come from `fakeman-app/src/theme.rs`; views never hard-code styles. Light and dark are two token sets, not two code paths.
- Code stays cross-platform: Cmd instead of Ctrl on macOS, `cfg(target_os)` branches, OS data directories via `directories`.

## UI changes

There are no automated UI tests, so:

- Put logic in testable code (`state.rs`, `mapping.rs`, `transfer.rs`, `fakeman-core`) and unit-test it there; keep views thin.
- Run the app against a scratch database, never the real one:
  ```powershell
  $env:FAKEMAN_DB = "$env:TEMP\fakeman-scratch\fakeman.db"; cargo run -p fakeman-app
  ```
  ```sh
  FAKEMAN_DB=/tmp/fakeman-scratch/fakeman.db cargo run -p fakeman-app
  ```
- Exercise the change by hand, including empty states, errors and keyboard shortcuts (Ctrl on Windows, Cmd on macOS). Check both themes if you touched styling.
- Attach screenshots (before and after where it helps) to the PR, with synthetic data only. Remove any temporary demo hooks before committing.
- Windows is the target: say in the PR whether you looked at it on Windows or only on macOS.
