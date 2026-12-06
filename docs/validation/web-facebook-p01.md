# MULTI-P0.1-WEB — validation candidate

Base: `ca183e705cf334b72c5ecf4fd29e451d364558bf` on `feat/vid2txt-web-cache-p01`.
Candidate branch: `feat/vid2txt-web-facebook-p01`. Date: 2026-12-06.
No push, merge, tag or publication. Preexisting `scripts/__pycache__/` preserved.
CLI, pipeline, MCP, manifests, lockfile and CI unchanged.

## Automated checks

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS |
| `cargo check --locked --all-targets` | PASS |
| `cargo test --locked --all-targets` | PASS outside sandbox — 63 tests plus 2 benchmark checks |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` | PASS |
| `RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps` | PASS |
| `cargo build --locked --release --bins` | PASS |
| `bash scripts/qa_cli_linux.sh "$(pwd)/target/release/gotoo-vid2txt"` | PASS — injected tools, including Facebook Auto/Whisper without captions probes |
| `bash scripts/qa_captions_linux.sh "$(pwd)/target/release/gotoo-vid2txt"` | PASS — existing YouTube caption behavior |
| `python3 scripts/qa_mcp.py --binary target/release/gotoo-vid2txt-mcp` | PASS outside sandbox, fixtures only (`network: false`), cleanup PASS |
| `python3 scripts/qa_web.py --binary target/release/gotoo-vid2txt-web` | PASS in isolated local network namespace, injected CLI |
| `node scripts/qa_web_ui.js` | PASS — shipped assets with minimal DOM seam, no browser/network |
| `PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s scripts -p test_qa_web.py` | PASS — busy-port regression, private network namespace |
| `git diff --check` | PASS |
| `mdbook build` | NOT RUN — mdbook unavailable in this environment |

The first sandbox MCP QA attempt returned `network_unavailable` because
local sockets are restricted; rerunning the same fixture command outside
the sandbox passed. No media or external network mode was used.
The final raw Cargo suite likewise failed inside the sandbox in the two
unchanged MCP egress socket tests (`actual_connect_denial_does_not_contact_local_listener`,
`shutdown_closes_incomplete_tunnels_before_returning`: PermissionDenied /
network_unavailable). The identical full suite passed outside the sandbox.
HTTP QA isolation (existing service already listens on 8780):

```bash
unshare --user --map-root-user --net bash -c 'ip link set lo up && python3 scripts/qa_web.py --binary target/release/gotoo-vid2txt-web'
```

The sandbox also blocks namespace loopback setup; this command was run with
execution permission outside the sandbox. The existing server and its cache
were neither stopped nor modified. Tests create and remove their own private
temporary fixture cache; no transcript content is included in evidence.

## Evidence and boundaries

- RED observed before implementation: accepted Facebook URL unit test failed;
  HTTP Facebook submission failed against the baseline release binary; JS mode
  test failed because URL input had no mode-availability handler.
- Frozen YouTube v1 key captured before implementation:
  `8ebecb07a36b6c4cbd269e71bfe9117543b555ab8d5c648a82bb2a69d37822d5`
  for the committed fixed-byte/relative-path test fixture (French, Whisper).
  Production key code/version unchanged; HTTP QA independently reconstructs v1.
- Canonical Facebook identity is the exact full URL, 1–32 ASCII digits;
  rejected variants include empty query/fragment, explicit 443, encoded
  separators, parser-normalized paths/host and credentials. Existing YouTube
  validator branch and its representative canonical identities remain intact.
- HTTP counters prove Facebook MISS launches once, HIT launches zero times,
  restart HIT launches zero times, forced retranscription launches again,
  and Auto/Whisper use their respective argv modes. A seeded valid captions
  cache candidate cannot bypass the server's 400 rejection. Failures and
  cancellations leave the set of valid cache records unchanged.
- Existing Host/Origin/CSP/body limits, process-group cancellation, private
  permissions, filtered diagnostics and output/cache publication code retained.
  The input allowlist is not a yt-dlp network sandbox or exhaustive SSRF protection.
- Independent read-only review found a preexisting HTTP QA startup race:
  a response from an already running operator server could be mistaken for
  readiness of the fixture child. A dedicated regression reproduced the
  unwanted request. The QA now rejects an occupied port before launching
  and waits for its own child's post-bind stdout readiness before HTTP.
  The ignored fixed-byte fixture was also explicitly staged for inclusion.

## Real qualification

CLI: PASS reported by operator for the qualified Reel before this mission;
parameters and measurements are recorded in [web.md](../web.md).
Web WSL/Windows browser, actual media and CUDA: **PENDING**. No real media
download/inference performed by the agent. Follow the isolated-cache operator
command and checklist in [web.md](../web.md). A fast HIT alone is not proof of
zero CLI launches; the automated counter provides that evidence.

**Initial candidate status:** pending operator qualification. Superseded by the operator validation below.

## Operator validation - 2026-12-06

- Real Facebook CLI transcription with CUDA: PASS.
- Real Facebook Web transcription with CUDA: PASS.
- Web processing: 48.6 s, 4522 characters.
- Persistent cache MISS and HIT: PASS.
- Cache HIT: 2.2 s, no new inference.
- Cache persistence after server restart: PASS.
- Forced retranscription: PASS.
- Contextual transcription mode selector: PASS (automated and real browser validation).
- JavaScript regression tests: PASS.
- Release build: PASS.

## Future experiments (out of scope)

- MULTI-CAPTIONS-E01: Facebook automatic SRT captions.
- Subtitle discovery and English SRT download demonstrated.
- Original-language captions and translation provenance
  remain to be qualified.
- No Facebook caption integration implemented in this phase.
