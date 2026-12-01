#!/usr/bin/env python3
"""Exercise real schema, generic renderer and the real CLI dry-run parser."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
binary = Path(sys.argv[1]).resolve()
schema = json.loads(subprocess.check_output([str(binary), "schema"], timeout=10))
assert schema["opencli"] == "0.1.0"
renderer = ROOT / "lab" / "cli-ui" / "renderer.js"
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "schema.json"
    path.write_text(json.dumps(schema), encoding="utf-8")
    raw = subprocess.check_output(["node", str(ROOT / "lab" / "cli-ui" / "test.cjs"), str(path)], timeout=10)
    argv = json.loads(raw)
    result = subprocess.run([str(binary), *argv[1:]], capture_output=True, text=True, timeout=10)
    assert result.returncode == 0, result.stderr
    assert "Exporter    : Json" in result.stdout, result.stdout
    output = Path(tmp) / "demo.html"
    subprocess.run([sys.executable, str(ROOT / "scripts" / "render_cli_ui.py"), "--binary", str(binary), "--output", str(output)], check=True)
    content = output.read_text(encoding="utf-8")
    assert "__SCHEMA__" not in content and "__RENDERER__" not in content and "__PRESENTATION__" not in content
    assert 'id="presentation"' in content and 'id="zero"' in content and 'id="rich"' in content
    assert "gotoo-vid2txt" in content
    assert not (Path(tmp) / "transcription.json").exists()
print("CLI UI LAB P0.1: PASS (real CLI schema, generated argv, dry-run, generic second fixture)")
