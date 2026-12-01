#!/usr/bin/env python3
"""Serve only the generated CLI UI, in memory, on IPv4 loopback."""
import argparse
import base64
import hashlib
import subprocess
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from render_cli_ui import LAB, ROOT, read_presentation, render, schema_from_binary


def validate_schema(schema):
    if not isinstance(schema, dict) or schema.get("opencli") != "0.1.0":
        raise ValueError("contrat OpenCLI 0.1 attendu")
    info = schema.get("info")
    root = schema.get("command")
    if not isinstance(info, dict) or not isinstance(root, dict):
        raise ValueError("contrat sans info ou commande racine")
    if not isinstance(info.get("title"), str) or not isinstance(root.get("name"), str):
        raise ValueError("contrat sans nom de binaire")
    commands = root.get("commands")
    if not isinstance(commands, list) or not commands or not all(
        isinstance(c, dict) and isinstance(c.get("name"), str) for c in commands
    ):
        raise ValueError("contrat sans sous-commandes exploitables")
    return len(commands)


def content_security_policy():
    # The only executable script is the trusted renderer embedded in the page.
    source = (LAB / "renderer.js").read_bytes()
    digest = base64.b64encode(hashlib.sha256(source).digest()).decode("ascii")
    return (
        "default-src 'none'; script-src 'sha256-" + digest + "'; "
        "style-src 'unsafe-inline'; connect-src 'none'; "
        "frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    )


def make_server(page, port):
    # No SimpleHTTPRequestHandler, directory, route-to-file mapping or uploads.
    policy = content_security_policy()

    class Handler(BaseHTTPRequestHandler):
        def setup(self):
            self.request.settimeout(5)
            super().setup()

        def log_message(self, _format, *_args):
            # Do not log request URLs or potentially private query parameters.
            pass

        def respond(self, status, body=b"", content_type="text/plain; charset=utf-8"):
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Security-Policy", policy)
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Referrer-Policy", "no-referrer")
            if status == 405:
                self.send_header("Allow", "GET, HEAD")
            self.end_headers()
            if self.command != "HEAD" and body:
                self.wfile.write(body)

        def trusted_host(self):
            port = self.server.server_port
            return self.headers.get_all("Host") in (
                [f"127.0.0.1:{port}"],
                [f"localhost:{port}"],
            )

        def do_GET(self):
            if not self.trusted_host():
                self.respond(403, b"Local Host required")
                return
            path = self.path.partition("?")[0]
            if path == "/":
                self.respond(200, page, "text/html; charset=utf-8")
            elif path == "/favicon.ico":
                self.respond(204)
            else:
                self.respond(404, b"Not found")

        do_HEAD = do_GET

        def do_POST(self):
            self.respond(405 if self.trusted_host() else 403)

    return ThreadingHTTPServer(("127.0.0.1", port), Handler)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/gotoo-vid2txt")
    parser.add_argument("--port", type=int, default=8781, help="Local port (0 selects a free port)")
    parser.add_argument("--presentation", type=Path, help="Optional presentation JSON")
    args = parser.parse_args()
    if not 0 <= args.port <= 65535:
        parser.error("--port must be between 0 and 65535")
    print("GPE CLI UI Lab P0.1", flush=True)
    try:
        schema = schema_from_binary(args.binary)
        print("[PASS] Introspection du binaire CLI", flush=True)
        count = validate_schema(schema)
        print(f"[PASS] Contrat chargé : {count} commande(s)", flush=True)
        presentation = read_presentation(schema, args.presentation)
        page = render(schema, presentation).encode("utf-8")
        print("[PASS] Génération dynamique de l'IHM", flush=True)
        with make_server(page, args.port) as server:
            print("[PASS] Serveur HTTP local démarré", flush=True)
            print(f"Interface : http://127.0.0.1:{server.server_port}/", flush=True)
            print("Ctrl+C pour arrêter le serveur.", flush=True)
            try:
                server.serve_forever()
            except KeyboardInterrupt:
                print("\nServeur arrêté.", flush=True)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"[FAIL] Initialisation : {error}", file=sys.stderr, flush=True)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
