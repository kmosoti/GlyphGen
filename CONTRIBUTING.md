# Contributing to GlyphGen

## Branching & Release Workflow

- Land feature work via pull requests into `develop` (squash-merge) with no per-PR version tags and no hardcoded version strings in active code or CLI flags.
- `main` is protected and requires passing `ci` checks plus `@kmosoti` CODEOWNER approval.

## Architecture & Quality Gates

- Respect the inward-only hexagonal dependency graph:
  `glyphgen-cli` / `glyphgen-sdk` -> `adapters/*` -> `glyphgen-ports` -> `glyphgen-kernel`.
- Keep `glyphgen-kernel` pure sans-I/O (only `serde` and `serde_json` dependencies; `#![forbid(unsafe_code)]`).
- Keep `glyphgen-ports` `#![forbid(unsafe_code)]` with `glyphgen-kernel` as its sole dependency.
- Never commit personal career data, SQLite databases, `.local.toml` files, or generated `dist/` outputs.

Run the full local gate before opening a PR:

```sh
cargo run --package xtask --locked -- check
cargo check -p glyphgen-sdk --locked --no-default-features
```
