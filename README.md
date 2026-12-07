# GlyphGen

Sans-I/O hexagonal Rust CLI and SDK (`1.100.1`, Edition 2024) for career-graph management, quarantined LLM ingestion/sequencing, and ATS-compliant PDF & `.docx` compilation from a single typed IR (`ResolvedResume`).

## Architecture

- `crates/glyphgen-kernel`: Pure sans-I/O domain logic (`CareerGraph`, `ResolvedResume`, ATS linter, fail-closed privacy linter, LLM prompt/proposal validation).
- `crates/glyphgen-ports`: Pure trait boundaries (`GraphStore`, `LlmPort`, `SecretOverlayPort`, `FontPackPort`, `DocumentRenderer`, `ArtifactVerifier`).
- `crates/glyphgen-sdk`: Feature-gated library facade (`sqlite`, `llm`, `pdf`, `docx`).
- `crates/glyphgen-cli`: Thin `clap` CLI (`glyphgen`).
- `adapters/store-sqlite`: `rusqlite` (`STRICT` tables, `FTS5`, recursive CTE lineage, WAL mode).
- `adapters/llm-openai-compat` & `adapters/llm-fake`: OpenAI-compatible HTTP client (loopback-safe for local Ollama/`llama.cpp`/vLLM) and offline fake.
- `adapters/render-pdf`: `embedded-typst` + `typst` + `typst-pdf` with embedded OFL `Liberation Sans` fonts and 1-page memory gate.
- `adapters/render-docx`: `docx-rs` single-column OOXML builder + strict linear XML verifier.

## Quick Start

```sh
cargo xtask check
cargo run -p glyphgen-cli -- init --db /tmp/glyphgen-smoke.db --seed-synthetic
cargo run -p glyphgen-cli -- check --db /tmp/glyphgen-smoke.db --variant platform-sre --format pdf,docx --policy public
cargo run -p glyphgen-cli -- graph --db /tmp/glyphgen-smoke.db search OpenTelemetry
```
