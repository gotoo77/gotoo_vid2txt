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

## Run

```sh
cargo build --locked --release --bin gotoo-vid2txt
python3 scripts/render_cli_ui.py --binary target/release/gotoo-vid2txt --output /tmp/cli-ui.html
```

Open the HTML file locally, select transcribe or doctor, change parameters,
and inspect the exact argv array and shell-quoted command. The generated
file contains no server, dependency CDN or remote calls. It does not invoke
the command or bypass the existing Web server's restrictions. Paths are
visible only for composing a local command, not exposed to Web execution.
Only explicit values are included, so existing TOML and CLI defaults retain
their precedence. The renderer is not a substitute for the real parser or
all runtime business rules.

```sh
python3 scripts/qa_cli_ui.py target/release/gotoo-vid2txt
```

The test uses the real binary's schema and generated argv with dry-run, plus
a second synthetic command using the same JS renderer. No network, media,
GPU or new dependencies. Existing CI gates remain unchanged.

Next decision: integrate a generated subset into WEB-P0.2 only after
qualification and review of security/exposure. The cache and persistent
history remain separate experiments; execution lifecycle remains handled by
the existing observable Web pipeline. No merge or release implicit.
