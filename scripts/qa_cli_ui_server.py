#!/usr/bin/env python3
"""Verify the actual launcher, advertised root, and strict HTTP surface."""
import base64
import hashlib
import http.client
import os
import re
import selectors
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "serve_cli_ui.py"
binary = Path(sys.argv[1]).resolve()


def request(port, path, method="GET", host=None):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        connection.request(method, path, headers={"Host": host or f"127.0.0.1:{port}"})
        response = connection.getresponse()
        return response.status, dict(response.getheaders()), response.read()
    finally:
        connection.close()


with tempfile.TemporaryDirectory() as tmp:
    # Even a file in the launch cwd must be inaccessible over HTTP.
    Path(tmp, "private.txt").write_text("PRIVATE-SENTINEL", encoding="utf-8")
    process = subprocess.Popen(
        [sys.executable, str(SCRIPT), "--binary", str(binary), "--port", "0"],
        cwd=tmp, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    try:
        output = b""
        deadline = time.monotonic() + 15
        with selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            while time.monotonic() < deadline:
                if not selector.select(max(0, deadline - time.monotonic())):
                    break
                data = os.read(process.stdout.fileno(), 4096)
                if not data:
                    break
                output += data
                match = re.search(rb"Interface : http://127\.0\.0\.1:(\d+)/\n", output)
                if match:
                    break
            else:
                match = None
        match = re.search(rb"Interface : http://127\.0\.0\.1:(\d+)/\n", output)
        assert match, output.decode("utf-8", errors="replace")
        port = int(match.group(1))
        assert output.count(b"[PASS]") == 4, output
        status, headers, body = request(port, "/")
        assert status == 200 and b"gotoo-vid2txt" in body
        assert b"Directory listing" not in body
        assert b'id="presentation"' in body and b'id="zero"' in body and b'id="rich"' in body
        assert b"__PRESENTATION__" not in body
        assert headers["Cache-Control"] == "no-store"
        assert headers["X-Content-Type-Options"] == "nosniff"
        # Verify the CSP hash against the executable script actually served.
        script = re.search(rb"<script>(.*?)</script>", body, re.S).group(1)
        digest = base64.b64encode(hashlib.sha256(script).digest()).decode("ascii")
        assert f"'sha256-{digest}'" in headers["Content-Security-Policy"]
        assert request(port, "/?test=1")[2] == body
        assert request(port, "/", host=f"localhost:{port}")[0] == 200
        head_status, head_headers, head_body = request(port, "/", method="HEAD")
        assert head_status == 200 and head_body == b""
        assert int(head_headers["Content-Length"]) == len(body)
        for path in ["/private.txt", "/etc/passwd", "/../private.txt", "/%2e%2e/private.txt",
                     "/.X11-unix/", "/gpe-cli-ui-lab.html", "/scripts/serve_cli_ui.py"]:
            status, _, body = request(port, path)
            assert status == 404 and b"PRIVATE-SENTINEL" not in body, path
        assert request(port, "/favicon.ico")[0] == 204
        assert request(port, "/", host="evil.example")[0] == 403
        assert request(port, "/", method="POST")[0] == 405
        print("CLI UI LAB launcher HTTP surface: PASS")
    finally:
        if process.poll() is None:
            process.send_signal(signal.SIGINT)
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        process.stdout.close()
    assert process.returncode == 0, process.returncode
    result = subprocess.run(
        [sys.executable, str(SCRIPT), "--binary", str(Path(tmp, "missing"))],
        capture_output=True, timeout=10,
    )
    assert result.returncode != 0 and b"[FAIL]" in result.stderr
    assert b"Interface :" not in result.stdout
print("CLI UI LAB launcher startup failure: PASS")
