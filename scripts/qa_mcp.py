#!/usr/bin/env python3
"""Real stdio MCP client. Fixture mode by default; --network explicitly enables YouTube."""
import argparse
import copy
import json
import os
from pathlib import Path
import queue
import subprocess
import tempfile
import threading

URL = "https://www.youtube.com/watch?v=ZGwkmFHDMd0"


class ToolError(Exception):
    def __init__(self, code):
        self.code = code


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--network", action="store_true")
    parser.add_argument("--yt-dlp-bin", type=Path, help="Trusted standalone or virtualenv executable for network mode")
    parser.add_argument("--proof", type=Path)
    parser.add_argument("--timeout-seconds", type=int, default=90)
    args = parser.parse_args()
    proof = {"transport": "stdio", "network": args.network, "dialogue": []}
    with tempfile.TemporaryDirectory(prefix="vid2txt-mcp-client-") as temporary:
        root = Path(temporary)
        scratch = root / "scratch"
        scratch.mkdir(mode=0o700)
        command = [str(args.binary.resolve()), "--scratch-root", str(scratch),
                   "--timeout-seconds", str(args.timeout_seconds)]
        if args.network and args.yt_dlp_bin:
            command += ["--yt-dlp-bin", str(args.yt_dlp_bin.resolve())]
        if not args.network:
            fixture = Path(__file__).resolve().parent.parent / "tests/fixtures/mcp/tool.py"
            for name in ("yt-dlp", "ffmpeg", "whisper-cli"):
                path = root / name
                path.write_bytes(fixture.read_bytes())
                path.chmod(0o700)
            (root / "scenario").write_text("manual")
            (root / "model.bin").write_text("fixture")
            command += ["--yt-dlp-bin", str(root / "yt-dlp"),
                        "--ffmpeg-bin", str(root / "ffmpeg"),
                        "--whisper-bin", str(root / "whisper-cli"),
                        "--model", str(root / "model.bin")]
        process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                   stderr=subprocess.DEVNULL, text=True, encoding="utf-8")
        messages = queue.Queue()

        def reader():
            try:
                for line in process.stdout:
                    messages.put(json.loads(line))
            except Exception:
                messages.put({"client_error": "invalid_protocol_output"})
            finally:
                messages.put({"client_error": "server_closed"})

        threading.Thread(target=reader, daemon=True).start()
        next_id = 0

        def exchange(method, params, notification=False):
            nonlocal next_id
            request = {"jsonrpc": "2.0", "method": method, "params": params}
            if not notification:
                next_id += 1
                request["id"] = next_id
            process.stdin.write(json.dumps(request) + "\n")
            process.stdin.flush()
            proof["dialogue"].append({"sent": request})
            if notification:
                return None
            while True:
                response = messages.get(timeout=args.timeout_seconds + 10)
                if "client_error" in response:
                    raise RuntimeError(response["client_error"])
                if response.get("id") == next_id:
                    saved = copy.deepcopy(response)
                    # Persist protocol/schema evidence, never real transcript text,
                    # provider URLs or local executable paths.
                    result = saved.get("result", {})
                    if "structuredContent" in result:
                        result.pop("content", None)
                        structured = result["structuredContent"]
                        if args.network:
                            if "title" in structured:
                                structured["title"] = "<untrusted title omitted>"
                            for segment in structured.get("segments", []):
                                segment["text"] = "<untrusted transcript omitted>"
                    proof["dialogue"].append({"received": saved})
                    if "error" in response:
                        raise RuntimeError("JSON-RPC error")
                    return response["result"]

        verdict, exit_code = "FAIL", 1
        try:
            initialized = exchange("initialize", {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "vid2txt-python-integration", "version": "0.1"}})
            assert "tools" in initialized["capabilities"]
            exchange("notifications/initialized", {}, notification=True)
            listed = exchange("tools/list", {})
            assert {t["name"] for t in listed["tools"]} == {"video_info", "transcribe"}
            for tool in listed["tools"]:
                assert tool["inputSchema"]["additionalProperties"] is False
                assert "outputSchema" in tool
            info = exchange("tools/call", {"name": "video_info", "arguments": {"url": URL}})
            info_error = info["structuredContent"]["error"]["code"] if info.get("isError") else None
            if not info_error:
                assert info["structuredContent"]["video_id"] == "ZGwkmFHDMd0"
                assert info["structuredContent"]["duration_seconds"] > 0
            result = exchange("tools/call", {"name": "transcribe", "arguments": {
                "url": URL, "language": "fr", "mode": "auto",
                "start_seconds": 840, "end_seconds": 1080}})
            if info_error:
                raise ToolError(info_error)
            if result.get("isError"):
                raise ToolError(result["structuredContent"]["error"]["code"])
            else:
                value = result["structuredContent"]
                assert value["selection"] == {"start_ms": 840000, "end_ms": 1080000}
                assert value["segments"] and value["language"].split("-")[0] == "fr"
                assert value["provenance"]["backend"]
                assert value["partial_inference"] is False
                assert all(s["start_ms"] < 1080000 and s["end_ms"] > 840000 for s in value["segments"])
                verdict, exit_code = "PASS", 0
        except ToolError as error:
            proof["acceptance_error"] = error.code
            # Only an explicitly recognized provider refusal proves an external
            # blocker; arbitrary tool errors might be implementation defects.
            if args.network and error.code in {"provider_rate_limited", "provider_restricted"}:
                verdict, exit_code = "BLOCKED", 3
        except (RuntimeError, AssertionError, KeyError, queue.Empty):
            proof["client_error"] = "protocol_or_contract_failure"
        finally:
            process.stdin.close()
            try:
                process.wait(timeout=8)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
                verdict, exit_code = "FAIL", 1
            if list(scratch.iterdir()):
                verdict, exit_code = "FAIL", 1
                proof["cleanup"] = "FAIL"
            else:
                proof["cleanup"] = "PASS"
            proof["verdict"] = verdict
            if args.proof:
                # Create only: never overwrite an existing report or follow symlinks.
                fd = os.open(args.proof, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                with os.fdopen(fd, "w", encoding="utf-8") as output:
                    json.dump(proof, output, ensure_ascii=False, indent=2)
                    output.write("\n")
            print(json.dumps({"verdict": verdict, "network": args.network,
                              "acceptance_error": proof.get("acceptance_error"),
                              "cleanup": proof["cleanup"]}))
        return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
