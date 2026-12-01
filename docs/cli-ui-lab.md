# GPE CLI UI Lab P0.1 (experiment, not production Web UI)

Hypothesis: reflect the actual clap declarations once, and use a generic browser
renderer instead of maintaining another list of arguments.

- OpenCLI 0.1 projection: command names, descriptions, positional arguments,
  options, aliases, arity, accepted values, requiredness.
- Explicit `gpe.cli-ui` metadata: default spellings, exposure groups and one
  audited runtime rule. OpenCLI does not standardize these UI semantics.
- Usage's clap exporter and The CLI Spec were considered. Both are useful,
  but reflection alone cannot recover all runtime validation. For this spike
  there are no added Cargo dependencies and no claim of complete OpenCLI
  compliance (not independently validated against a normative schema).
- Unsupported argument arity/action or missing exposure classification
  fails closed. Help, version and schema itself are intentionally omitted.
- The prototype supports leaf commands with one value per option and boolean
  switches. It does not claim support for arbitrary CLIs or clap features.

## Presentation layer (P0.1b)

The same real CLI schema feeds Zero-config and Enriched UI. The optional
`lab/cli-ui/presentation.json` is auto-selected for gotoo-vid2txt. Both modes
use the same argument composer, preserve form state by command, and retain
all fields. Unlisted fields fall back to their original exposure group.

The experimental presentation format is not an OpenCLI standard. Version 1
supports titles, subtitles, three hex theme colors, one/two columns, ordered
groups, labels/help/placeholders, radio/select and text/suggestions widgets.
Suggestions are not an allowlist. Local-only metadata cannot be mixed into
a user-parameter group. Unknown properties/fields, incompatible widgets,
unknown enum choices, duplicate fields and invalid colors are rejected.
There are no executable scripts, arbitrary CSS, changes to CLI defaults or
new execution capabilities in the presentation contract.

Use the JSON editor in the UI to apply or reset a profile in memory. An invalid
edit leaves the current view intact. For persistence, save your own JSON file
and use `python3 scripts/serve_cli_ui.py --presentation /path/to/profile.json`.
The standalone renderer accepts the same option. Loading another CLI contract
resets the profile to Zero-config. The UI validates presentation semantics in
the browser; an invalid initial presentation falls back to Zero-config
with an explicit error. Malformed JSON fails at launcher startup. The launcher does not
claim semantic validation before browser load. Tests exercise profile validation,
complete field coverage and the unchanged argument composer.

## Run

```sh
cargo build --locked --release --bin gotoo-vid2txt
python3 scripts/serve_cli_ui.py
```

Open the exact URL printed by the launcher (default http://127.0.0.1:8781/).
The launcher introspects the compiled binary, generates the HTML in memory,
and exposes only GET/HEAD at the root and an empty favicon response.
There is no document root, directory listing or HTTP access to local files.
Host is restricted to loopback names, caching is disabled, and the trusted
renderer is covered by a CSP script hash. Ctrl+C stops the server.
Use `--binary` for another trusted compatible executable or `--port` to
choose a different local port. An invalid binary, schema or occupied port
fails before the launcher advertises the URL.

Select transcribe or doctor, change parameters, and inspect the exact argv
array and shell-quoted command. The page has no CDN or remote calls.
It does not invoke commands or bypass the existing Web server's restrictions.
Paths are visible only for composing a local command, not exposed to Web
execution. Standalone HTML export remains available with
`scripts/render_cli_ui.py --binary ... --output ...`. Do not serve /tmp
or any directory containing unrelated files.
Only explicit values are included, so existing TOML and CLI defaults retain
their precedence. The renderer is not a substitute for the real parser or
all runtime business rules.

```sh
python3 scripts/qa_cli_ui.py target/release/gotoo-vid2txt
python3 scripts/qa_cli_ui_server.py target/release/gotoo-vid2txt
```

The test uses the real binary's schema and generated argv with dry-run, plus
a second synthetic command using the same JS renderer. The launcher test
checks actual startup output, the advertised root, HTTP headers, denied
file paths, denied Host, denied POST, Ctrl+C and initialization failure.
No external network, media, GPU or new dependencies. Existing CI gates
remain unchanged.

Next decision: integrate a generated subset into WEB-P0.2 only after
qualification and review of security/exposure. The cache and persistent
history remain separate experiments; execution lifecycle remains handled by
the existing observable Web pipeline. No merge or release implicit.
