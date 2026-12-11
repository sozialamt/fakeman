# Contributing to fakeman

Thanks for helping. The rules for changing the code (project layout, commands, definition of done, invariants) live in [AGENTS.md](AGENTS.md) and apply to humans and AI agents alike. This file covers the process around them.

## Setting up

Install Rust with rustup; the repo pins its version in `rust-toolchain.toml`. On Windows, use the MSVC toolchain with the Visual Studio "Desktop development with C++" workload; on macOS, the Xcode Command Line Tools. Then `cargo run -p fakeman-app`. When trying things out, point `FAKEMAN_DB` at a scratch file so your own endpoints stay untouched (see [README.md](README.md)).

## Proposing a change

1. Open or find an issue for anything larger than a small fix, so the design can be agreed first. [docs/PLAN.md](docs/PLAN.md) lists what is planned and what is out of scope for good (multipart uploads, for example).
2. Check open pull requests and branches for the same work, and branch from the integration branch named in AGENTS.md.
3. Keep each pull request to one feature or fix, with tests, and update PLAN.md or README.md when behaviour changes.
4. Open the pull request against the integration branch and fill in the template. CI must be green.

## Review and merging

The maintainer reviews and merges. Pull requests in the open stack are merged in order, bottom first.

## Reporting bugs

Open an issue with the fakeman version or commit, Windows or macOS version, steps to reproduce, what you expected and what happened. For startup or database problems, say which branch or build last opened the database: a database migrated by a newer build cannot be used by an older one. Never attach your `fakeman.db`; it holds your endpoints, including any auth headers.
