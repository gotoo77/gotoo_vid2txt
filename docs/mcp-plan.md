# Vid2txt-MCP v0.1 Implementation Plan

> Execution: superpowers:executing-plans, inline implementation and one independent final review.

**Goal:** expose public YouTube metadata and timestamped transcripts over MCP stdio.
**Architecture:** approved [design](mcp-design.md), same crate, separate binary,
shared business command builders/parsers, bounded Linux execution and YouTube-only CONNECT relay.
**Tech Stack:** Rust 1.88+, rmcp 3.12.0, Tokio, serde, existing external tools.
**Spec:** user mission and `docs/mcp-design.md`, approved 2026-11-28.

## Global constraints

CLI unchanged; MCP Linux/WSL only; no synthetic timestamps, cookies or secrets;
no provider restriction bypass; no database, HTTP service, JS dependency,
GPE-Agent/FGH work, merge, push or deployment. Two tools only.

## Review focus

1. Redirect to localhost / DNS rebinding must fail before the destination is contacted.
2. Leader exit, timeout, cancellation and EOF must clean up descendants and scratch.
3. Missing timestamps or detected language must fail rather than fabricate data.
4. Large stdout, files, metadata and protocol frames must be bounded before parsing.
5. CLI QA and cross-platform compilation must keep the existing behavior.

## Task 1 — typed contract and regression tests

Files: `tests/mcp_stdio.rs`, `tests/fixtures/mcp/`, `src/mcp/contract.rs`.
Interfaces: `VideoInfoRequest`, `TranscribeRequest`, `VideoInfo`, `Transcription`,
`McpFailure`; existing `Transcript` and `Segment` are reused.

- [x] Write stdio integration tests and fixtures for initialize/list/call, schema,
  validation, manual/automatic captions, fallback, absolute intervals and errors.
- [x] Execute against the initial package; expected failure: MCP binary absent.
- [x] Implement strict URL/argument validation and typed, versioned result contracts.
- [x] Reject unknown fields, private/local URL tricks and unsupported metadata.

## Task 2 — supervised execution and constrained egress

Files: `src/mcp/process.rs`, `src/mcp/egress.rs`, shared adapter builders.
Interfaces: `Execution::run(Command)`, per-call relay handle, private scratch.

- [x] Add tests first for actual rejected CONNECT connections, private resolved IPs,
  stdout overflow, deadlines, child groups, cancellation, scratch and busy admission.
- [x] Observe failure, then implement bounded execution and fixed YouTube egress.
- [x] Reuse caption selection/parsing with strict timestamp prevalidation; add
  Whisper JSON parser without changing CLI TXT execution.
- [x] Bound all tunnels cumulatively; pin checked DNS answers; disallow native
  download escape through external downloaders and FFmpeg network protocols.

## Task 3 — MCP adapter and complete deterministic proof

Files: `src/mcp/mod.rs`, `src/bin/gotoo-vid2txt-mcp.rs`, `Cargo.toml`, `Cargo.lock`.
Interfaces: two tools, SDK `ServerHandler`, stdio only, cancellation context.

- [x] Add official SDK and Linux-only dependencies, preserve existing CLI targets.
- [x] Connect tools to shared commands/parsers and bounded orchestration.
- [x] Run `cargo test --test mcp_stdio` and unit tests; expected PASS.
- [x] Include hostile fixtures, provider failures, missing model, malformed output,
  result filtering versus full inference, no-match intervals, language/provenance.

## Task 4 — real acceptance, documentation and final review

Files: `scripts/qa_mcp_network.py`, `docs/mcp.md`, `docs/mcp-validation.md`, README/book/CI.

- [x] Run real MCP protocol over subprocess pipes with deterministic tools.
- [x] Separately call the supplied YouTube URL, fr/auto/840–1080; report exact result.
- [x] Verify Codex CLI config read-only, without changing active user config.
- [x] Run fmt, check, workspace tests, all-target tests, strict workspace/all-feature
  Clippy, strict rustdoc, release, both existing QA scripts and mdBook if available.
- [x] Independent review, regression tests for important findings, rerun gates.
- [x] Record initial/final SHA, files, exact checks, proof and reproduction;
  commit locally, stop before push/merge/release.

## Execution ledger

- Baseline PASS recorded in design. Approved GO received; no further design gate.
- Known provider blocker: initial real French caption download HTTP 429.
- Ruling: dedicated approved branch in the current checkout; no extra worktree.
- Ruling: CLI TXT remains unchanged; MCP uses additional Whisper JSON path.

- Tasks 1–4 complete: 55 Rust tests and 14 local gates PASS; actual network criterion BLOCKED HTTP 429, cleanup PASS. Independent review fixes verified by deterministic regressions. Detailed evidence: docs/mcp-validation.md.
- Final ruling: caption absence is based on the extractor-reported catalog; known PO-token omissions fail closed, unknown silent omissions remain a documented boundary.
- Approved finishing choice: preserve the dedicated branch, no merge, push or deployment.
