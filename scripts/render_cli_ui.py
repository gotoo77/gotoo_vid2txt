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
    return template.replace("__SCHEMA__", serialized, 1).replace("__RENDERER__", renderer, 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--binary", type=Path)
    source.add_argument("--schema-file", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.binary:
        raw = subprocess.check_output([str(args.binary.resolve()), "schema"], timeout=10)
        schema = json.loads(raw)
    else:
        schema = json.loads(args.schema_file.read_text(encoding="utf-8"))
    args.output.write_text(render(schema), encoding="utf-8")
    print(f"Generated: {args.output}")


if __name__ == "__main__":
    main()
