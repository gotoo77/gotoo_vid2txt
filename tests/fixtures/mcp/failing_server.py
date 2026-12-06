#!/usr/bin/python3
"""MCP peer for testing that the acceptance client cannot hide tool errors."""
import json
from pathlib import Path
import sys
for line in sys.stdin:
    request = json.loads(line)
    if "id" not in request:
        continue
    method = request["method"]
    if method == "initialize":
        result = {"capabilities": {"tools": {}}}
    elif method == "tools/list":
        result = {"tools": [{"name": name, "inputSchema": {"additionalProperties": False}, "outputSchema": {}} for name in ("video_info", "transcribe")]}
    else:
        name = request["params"]["name"]
        broken = (Path(__file__).name == "fail-info" and name == "video_info") or (Path(__file__).name == "fail-transcribe" and name == "transcribe")
        if broken:
            result = {"isError": True, "structuredContent": {"error": {"code": "dependency_failed"}}}
        elif name == "video_info":
            result = {"structuredContent": {"video_id": "ZGwkmFHDMd0", "duration_seconds": 1177}}
        else:
            result = {"structuredContent": {"selection": {"start_ms": 840000, "end_ms": 1080000}, "segments": [{"start_ms": 840000, "end_ms": 841000}], "language": "fr", "provenance": {"backend": "fixture"}, "partial_inference": False}}
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}),flush=True)
