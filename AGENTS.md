# AGENTS.md — WebDND Developer Guide

WebDND is an independent, mobile-first AI-DM D&D Web RPG project spun out from TalkDND. Development here is completely independent of TalkDND and uses no workflow-orchestration lock-in: pick whatever planning/coding workflow best fits the task.

## Scope & Architecture

- **Product**: Mobile-first portrait (360–430 CSS px baseline) Web RPG with a dedicated DM Harness (state machine, typed tools, explicit player permissions/projection) and configurable multi-model routing.
- **Engine & Rules**: Reuses the Rust `crates/combat-sim` engine and `rules/{combat,defaults,chargen}` SRD 5.1 / 5.2.1 data.
- **Persistence**: Single SQLite WAL database per campaign as the sole transaction authority (independent schema 1, client UUID v4 idempotent command IDs, no legacy CLI save import/export). First writable server target is Linux on local ext4.
- **Server Panic Policy**: Long-running Web server processes must NOT use `panic = "abort"`. Root `Cargo.toml` keeps `[profile.release] panic = "unwind"`.

## Privacy & Copyright Invariants

1. **Never commit copyrighted books, adventures, personal saves, or DM secrets** (`*.pdf`, `books/`, `saves/`, `**/dm-secrets.md`, `.local/`).
2. **Tracked rules data is SRD-only** (CC-BY-4.0, attributed in `NOTICE`).
3. **Never send private keys, DM secrets, or local saves** to public logs, issues, or unconfigured cloud endpoints. Player-facing APIs and event streams must enforce an explicit player projection.

## Review Feedback

- For WebDND reviews, post findings directly in the corresponding GitHub PR's Conversation. Include priority, affected files and lines, reproduction evidence, suggested fixes, and how the implementing agent can verify them. Summarize the outcome in chat with a link to the comment.
- If no matching PR can be identified, report that in chat. Do not create a PR or post to an unrelated thread solely to deliver feedback.

## Toolchain & Verification

- **Rust**: Keep tests strong (never skip, delete, or weaken assertions to pass).
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check`
  - `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check`
- **Python (`tools/pdf2md/`)**: Always invoke via `uv` (`uv sync --project tools/pdf2md` / `uv run --project tools/pdf2md ...`), never raw `pip` or `venv`.
