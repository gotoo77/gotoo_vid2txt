# Facebook Reels Web P0.1 Implementation Plan

> Execute inline with superpowers:executing-plans; use test-driven-development.

**Goal:** Accept explicitly qualified Facebook Reel URLs in the local Web UI and its existing private cache.

**Architecture:** Extend the Web URL validator using the existing `url` parser, leaving YouTube normalization unchanged. Reject Facebook captions-only submissions before job creation/cache access. Pass Auto and Whisper unchanged to the existing CLI, whose Auto path already skips YouTube captions for Facebook. Keep cache version 1 and its full canonical URL identity.

**Tech stack:** Existing Rust/Axum, embedded HTML/JS, Python injected HTTP QA; no dependencies added.

**Spec:** Operator mission `/mnt/i/MULTI-P0.1-WEB-prompt-codex.md`.

## Constraints and decisions

- Base: `ca183e705cf334b72c5ecf4fd29e451d364558bf` (`feat/vid2txt-web-cache-p01`). Remote refs verified on 2026-12-06: main remains `32520b1c856dc5079e12ccec8fbf47ff02cbf999`; cache is not integrated.
- Work branch: `feat/vid2txt-web-facebook-p01` in the requested checkout. Preserve preexisting `scripts/__pycache__/` and the operator cache (0700, eight existing entries; contents not read).
- Accept exactly `https://www.facebook.com/reel/<id>`, 1–32 ASCII digits. Preserve digits including leading zeroes; reject trailing slash, query (including empty), fragment (including empty), explicit port (including 443), credentials, escaped separators, parser-normalized variants and surrounding whitespace. YouTube contract remains unchanged.
- Existing full URL namespaces Facebook vs YouTube; no cache migration or purge. Binaries/config changes remain legitimate existing fingerprint invalidators.
- No CLI/MCP/pipeline/export edits, real downloads, authentication, cookies, external browser resources, CI relaxation, push, merge, tag or publication.
- Automated local checks are distinct from the pending operator WSL/browser/GPU qualification.

## Review focus

- URL parser normalization must not admit ambiguous raw Facebook inputs (default port, dot segments, backslashes, controls, encoded digits/host).
- Captions-only rejection must precede any cache reuse, even with a seeded valid cache record.
- Mode availability must recover on returning from Facebook to YouTube and after disabling/re-enabling form controls.
- Historical YouTube key compatibility must have an explicit frozen representative v1 fixture.
- Failed/cancelled Facebook jobs must not publish cache records; restart HIT must not launch the CLI.

## Tasks

- [x] Add failing Rust Facebook acceptance/rejection tests; capture a representative historical YouTube v1 key before implementation. Add cache identity dimension tests.
- [x] Extend only `canonical_url` and submission mode validation in `src/bin/gotoo-vid2txt-web.rs`; verify targeted Rust tests.
- [x] Extend `scripts/qa_web.py` with recorded argv, Facebook MISS/HIT/bypass/restart, mode rejection (including a seeded cache candidate), failure/cancellation and HTTP/security assertions. Observe failure on the baseline binary before rebuilding.
- [x] Update `web/index.html` / `web/app.js` labels, help and mode availability. Exercise embedded assets via HTTP; use available local JS tooling for interaction checks, or document exact manual checks.
- [x] Run fmt, locked check/tests/Clippy/rustdoc, release bins, injected CLI/captions/MCP/Web QA, diff check; inspect final diff independently.
- [x] Document supported forms, unchanged cache algorithm and its binary fingerprint caveat, operator CLI observation and exact isolated real-test command in `docs/web.md`. Record automated results separately; leave real Web qualification PENDING.

## Execution record

- Preflight: tracked tree clean, only expected Python bytecode untracked. Remote references match local references. CLI Auto already guards captions with `is_youtube_url`; no engine change needed.
- Implementation choices above are bounded defaults within the supplied mission, not new permanent preferences.
- Rust acceptance RED observed; unchanged v1 key frozen before implementation. Eight targeted Web/cache tests GREEN. Full suite GREEN outside sandbox (63 tests plus 2 benchmark checks); two unchanged MCP socket tests fail under sandbox restrictions.
- Injected CLI/captions/MCP/Web and shipped JS DOM-seam checks PASS. Strict Clippy, rustdoc, locked check, release bins and final format checks PASS. mdbook unavailable.
- Final independent review: no product defect found; identified ignored fixture inclusion (resolved by explicit staging) and a preexisting unsafe QA startup race.
- Ruling: fix QA startup safety within this mission — otherwise the documented offline QA might contact an existing operator service — costs a local socket probe and waiting for the child's post-bind readiness message.
- Final: fixed QA startup race — `test_busy_port_rejected_before_launch_or_request` RED→GREEN; complete corrected HTTP suite PASS in private network namespace. The fixture is tracked explicitly; no ignore policy changed.
- Final: Ruling: real browser/WSL, Facebook acquisition and CUDA behavior remain PENDING — these are expressly operator-only checks — automated evidence cannot qualify actual media or GPU execution.
