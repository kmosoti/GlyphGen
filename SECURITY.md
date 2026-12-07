# Security Policy

## Reporting a Vulnerability

Do not open public GitHub issues for security vulnerabilities or accidental PII exposure. Report security issues privately to the repository maintainer via the contact details linked on [kennedy.mosoti.dev](https://kennedy.mosoti.dev).

## Security & Privacy Invariants

1. **Zero Personal Data in Public Repositories:** This repository contains only synthetic zero-PII fixtures (`fixtures/synthetic/`). Private career SQLite databases (`*.db`, `*.sqlite`), `.local.toml` secret overlays, and rendered artifacts (`dist/`) must never be committed.
2. **Fail-Closed Public Policy:** Under `PrivacyPolicy::Public`, `glyphgen-kernel::ats::lint_privacy` rejects rendered output containing `mailto:`, email-like tokens, or 9–15 digit phone/SSN sequences.
3. **Quarantined LLM Ingestion & Sequencing:** `glyphgen-kernel` forces `NodeStatus::Proposed` on extracted nodes, requires verbatim source `evidence_quote` matches, and rejects unverified or hallucinated node IDs during sequencing.
4. **Transport Security:** `adapters/llm-openai-compat` requires `https://` for remote endpoints and permits plaintext `http://` strictly for loopback hosts (`127.0.0.1`, `localhost`, `[::1]`) with proxy routing disabled.
