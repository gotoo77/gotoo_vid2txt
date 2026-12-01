#!/usr/bin/env python3
"""Build a standalone CLI UI preview from a trusted binary's schema."""
import argparse
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LAB = ROOT / "lab" / "cli-ui"


def read_presentation(schema, path=None):
    if path is None and schema.get("command", {}).get("name") == "gotoo-vid2txt":
        path = LAB / "presentation.json"
    if path is None:
        return None
    with path.open("rb") as stream:
        raw = stream.read(1048577)
    if len(raw) > 1048576:
        raise ValueError("presentation file too large")
    return json.loads(raw)


def render(schema, presentation=None):
    serialized = json.dumps(schema, ensure_ascii=True).replace("<", "\\u003c")
    profile = json.dumps(presentation, ensure_ascii=True).replace("<", "\\u003c")
    template = (LAB / "index.html").read_text(encoding="utf-8")
    renderer = (LAB / "renderer.js").read_text(encoding="utf-8")
    # Split the trusted template before inserting any contract data.
    before, remainder = template.split("__SCHEMA__", 1)
    middle, remainder = remainder.split("__PRESENTATION__", 1)
    tail, after = remainder.split("__RENDERER__", 1)
    return before + serialized + middle + profile + tail + renderer + after


def schema_from_binary(binary):
    raw = subprocess.check_output([str(binary.resolve()), "schema"], timeout=10)
    return json.loads(raw)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--binary", type=Path)
    source.add_argument("--schema-file", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--presentation", type=Path, help="Optional presentation JSON")
    args = parser.parse_args()
    if args.binary:
        schema = schema_from_binary(args.binary)
    else:
        schema = json.loads(args.schema_file.read_text(encoding="utf-8"))
    args.output.write_text(render(schema, read_presentation(schema, args.presentation)), encoding="utf-8")
    print(f"Generated: {args.output}")


if __name__ == "__main__":
    main()
