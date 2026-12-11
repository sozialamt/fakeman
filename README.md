# fakeman
Postman but with fake data. Test your API endpoint with fake data.

## Using fakeman

| Shortcut | Action |
| --- | --- |
| Ctrl+Enter | Send the open endpoint |
| Esc | Cancel the running send |
| Ctrl+S | Save now (edits also save automatically) |
| Ctrl+N | New endpoint |
| Ctrl+D | Duplicate the open endpoint |

On macOS, use Cmd instead of Ctrl.

Endpoints are stored in `fakeman.db`. Set the `FAKEMAN_DB` environment variable to a file path to use another database, for example to try something out without touching your data. Window size, split positions and the light or dark theme are stored in `settings.json` in the same folder. On Windows that folder is `%APPDATA%\fakeman`, and on macOS it is `~/Library/Application Support/fakeman`.

The method button at the start of the URL bar switches between GET, POST, PUT, PATCH and DELETE. The **Params** tab adds query parameters, generated like body fields and appended to the URL for every request. GET requests never send a body, and DELETE sends one only when at least one field is enabled.

The **Text template** generator (`template.string`) builds a string from other generators: `ORD-{{number.int min=1000 max=9999}}-{{location.countryCode}}` gives `ORD-7339-BG`. Placeholders are generator keys, with options as `name=value` (quote values with spaces: `value="two words"`).

The **Data language** picker in the Body tab sets the locale of an endpoint's fake data (names, addresses, phone numbers and so on), using the 14 locales of the [`fake`](https://crates.io/crates/fake) crate. Generators with no data for a locale fall back to English.

**Import** and **Export** in the sidebar read and write endpoints as JSON, which also works as a backup. Imported endpoints are added as new copies. Import also accepts a single endpoint file such as [`crates/fakeman-core/examples/endpoint.json`](crates/fakeman-core/examples/endpoint.json).

## Development

Requires the Rust version pinned in `rust-toolchain.toml` (currently 1.98); rustup installs it automatically, or run `rustup toolchain install` in the repo. On Windows, use the MSVC toolchain with the Visual Studio "Desktop development with C++" workload; on macOS, the Xcode Command Line Tools.

```sh
cargo run -p fakeman-app
cargo test --workspace
```

See [docs/PLAN.md](docs/PLAN.md) for the architecture and phases.

## CI

CI runs on every push to `main` and `capy/templates` and on every pull request, whatever its base. A new push to the same branch or pull request cancels the run still in progress. The CI workflow (`.github/workflows/ci.yml`) has three jobs:

- `fmt`: `cargo fmt --all --check` (Ubuntu)
- `clippy`: `cargo clippy --workspace --all-targets --locked -- -D warnings` (Windows)
- `test`: `cargo test --workspace --locked`, then `cargo build -p fakeman-app --locked` (Windows)

Windows is the only platform checked by default. A `macos` job runs clippy, tests and the build on macOS when you tick the `macos` input on a manual run, or on every run once the repository variable `ENABLE_MACOS` is `true` (Settings → Secrets and variables → Actions → Variables). To run CI by hand on any branch:

```sh
gh workflow run ci.yml --ref <branch>
gh workflow run ci.yml --ref <branch> -f macos=true   # also run macOS
```

Pull requests also run the Tests touched workflow (`.github/workflows/tests-touched.yml`). Its `tests-touched` job fails when the pull request changes files under `crates/*/src/` but no tests. Changing a file under `crates/*/tests/`, a `tests.rs` or `*_tests.rs` file, anything in a `fixtures/` directory, or a line at or below the first `#[cfg(test)]` in a source file counts as a test change. When a change really needs no test, add the `no-tests-needed` label to the pull request; the job reruns and passes. To check a branch locally:

```sh
python3 .github/scripts/tests_touched.py origin/main HEAD
```

## Release

The Windows installer (NSIS) is built with [cargo-packager](https://github.com/crabnebula-dev/cargo-packager), using the settings under `[package.metadata.packager]` in `crates/fakeman-app/Cargo.toml`:

```sh
cargo install cargo-packager --locked
cd crates/fakeman-app
cargo packager --release
```

The installer is written to `target/packages`. To build it in CI, run the Release workflow from the Actions tab (Actions → Release → Run workflow). The installer is uploaded as the `fakeman-windows-installer` artifact. The app icon lives in `crates/fakeman-app/assets`, and `build.rs` embeds it in the executable.
