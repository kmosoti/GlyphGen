# GlyphGen Agent Entry Point

GlyphGen is a Rust `1.100.1` (Edition 2024) Sans-I/O, hexagonal CLI and SDK for managing a canonical career graph in SQLite, ingesting and sequencing unstructured career material through a quarantined LLM port, and compiling ATS-compliant PDF and `.docx` artifacts from a single typed IR (`ResolvedResume`).

## Non-Negotiable Invariants

1. **Inward-only hexagonal graph.** `glyphgen-cli` / `glyphgen-sdk` -> `adapters/*` -> `glyphgen-ports` -> `glyphgen-kernel`. Zero lateral adapter-to-adapter edges; zero runtime dependencies on `xtask`.
2. **Effect closure in `glyphgen-kernel`.** Zero I/O, clocks, filesystem, sockets, processes, environment reads, randomness, or async executors enter `glyphgen-kernel`. Both `glyphgen-kernel` and `glyphgen-ports` enforce `#![forbid(unsafe_code)]`.
3. **Zero PII in the repository.** Only synthetic zero-PII fixtures (`fixtures/synthetic/`) live in this repository. Private career databases (`*.db`, `*.sqlite`), local secret overlays (`.local.toml`), and generated outputs (`dist/`) stay gitignored and outside the repo.
4. **Quarantined LLM authority.** Unstructured ingestion requires grounded evidence quotes and always lands as `NodeStatus::Proposed`. Sequencing plans may only select and rank existing `Verified` node IDs.
5. **Dual-backend parity and ATS gates.** Both PDF (`embedded-typst` + `typst-pdf` with embedded OFL fonts) and DOCX (`docx-rs` pure OOXML) render from the exact same `ResolvedResume` IR and must pass post-render page-count and linear-reading-order verification.
6. **Pure-Rust verification.** Workspace architecture, lint, and test gates run via `cargo xtask check` with `$0` live LLM spend.
