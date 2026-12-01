#!/usr/bin/env python3
"""Build a standalone CLI UI preview from a trusted binary's schema."""
import argparse
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LAB = ROOT / "lab" / "cli-ui"


def render(schema):
    serialized = json.dumps(schema, ensure_ascii=True).replace("<", "\\u003c")
    template = (LAB / "index.html").read_text(encoding="utf-8")
    renderer = (LAB / "renderer.js").read_text(encoding="utf-8")
    # Split the trusted template before inserting any contract data.
    before, remainder = template.split("__SCHEMA__", 1)
    middle, after = remainder.split("__RENDERER__", 1)
    return before + serialized + middle + renderer + after


def schema_from_binary(binary):
    raw = subprocess.check_output([str(binary.resolve()), "schema"], timeout=10)
    return json.loads(raw)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--binary", type=Path)
    source.add_argument("--schema-file", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.binary:
        schema = schema_from_binary(args.binary)
    else:
        schema = json.loads(args.schema_file.read_text(encoding="utf-8"))
    args.output.write_text(render(schema), encoding="utf-8")
    print(f"Generated: {args.output}")


if __name__ == "__main__":
    main()
