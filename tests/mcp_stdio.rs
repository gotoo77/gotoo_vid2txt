#![cfg(target_os = "linux")]

use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const URL: &str = "https://www.youtube.com/watch?v=ZGwkmFHDMd0";

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    messages: Receiver<Value>,
    root: tempfile::TempDir,
    next: u64,
}

impl Client {
    fn start(scenario: &str, timeout: u64) -> Self {
        let binary = env!("CARGO_BIN_EXE_gotoo-vid2txt-mcp");
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("scratch")).unwrap();
        fs::write(root.path().join("scenario"), scenario).unwrap();
        fs::write(root.path().join("model.bin"), "fixture model").unwrap();
        for name in ["yt-dlp", "ffmpeg", "whisper-cli"] {
            let path = root.path().join(name);
            fs::write(&path, include_bytes!("fixtures/mcp/tool.py")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut child = Command::new(binary)
            .arg("--yt-dlp-bin")
            .arg(root.path().join("yt-dlp"))
            .arg("--ffmpeg-bin")
            .arg(root.path().join("ffmpeg"))
            .arg("--whisper-bin")
            .arg(root.path().join("whisper-cli"))
            .arg("--model")
            .arg(root.path().join("model.bin"))
            .arg("--scratch-root")
            .arg(root.path().join("scratch"))
            .args(["--timeout-seconds", &timeout.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = child.stdout.take().unwrap();
        let (tx, messages) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let value: Value = serde_json::from_str(&line.unwrap())
                    .expect("stdout must contain only JSON-RPC messages");
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            child,
            input,
            messages,
            root,
            next: 0,
        };
        let init = client.call(
            "initialize",
            json!({
                "protocolVersion":"2025-06-18", "capabilities":{},
                "clientInfo":{"name":"vid2txt-contract-test","version":"0.1"}
            }),
        );
        assert!(init.get("error").is_none(), "{init}");
        assert!(init["result"]["capabilities"]["tools"].is_object());
        client.notify("notifications/initialized", json!({}));
        client
    }
    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        let id = self.next;
        writeln!(
            self.input.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        id
    }
    fn notify(&mut self, method: &str, params: Value) {
        writeln!(
            self.input.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","method":method,"params":params})
        )
        .unwrap();
    }
    fn receive(&self, id: u64) -> Value {
        loop {
            let value = self
                .messages
                .recv_timeout(Duration::from_secs(12))
                .expect("MCP response within bounded time");
            if value["id"] == id {
                return value;
            }
        }
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        self.receive(id)
    }
    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.call("tools/call", json!({"name":name,"arguments":arguments}))
    }
    fn transcript(&mut self) -> Value {
        self.tool(
            "transcribe",
            json!({"url":URL,"language":"fr","mode":"auto","start_seconds":840,"end_seconds":1080}),
        )
    }
    fn scenario(&self, name: &str) {
        fs::write(self.root.path().join("scenario"), name).unwrap();
    }
    fn clean(&self) {
        let until = Instant::now() + Duration::from_secs(3);
        while fs::read_dir(self.root.path().join("scratch"))
            .unwrap()
            .next()
            .is_some()
        {
            assert!(Instant::now() < until, "temporary workspace leaked");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn wait_marker(&self, name: &str) {
        let until = Instant::now() + Duration::from_secs(5);
        while !self.root.path().join(name).exists() {
            assert!(Instant::now() < until, "missing test process marker");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.input.take();
        let until = Instant::now() + Duration::from_secs(8);
        while self.child.try_wait().unwrap().is_none() {
            if Instant::now() > until {
                self.child.kill().unwrap();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.wait();
    }
}

fn data(response: &Value) -> &Value {
    assert!(response.get("error").is_none(), "{response}");
    assert_ne!(response["result"]["isError"], true, "{response}");
    &response["result"]["structuredContent"]
}
fn failure(response: &Value, code: &str) {
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert_eq!(
        response["result"]["structuredContent"]["error"]["code"], code,
        "{response}"
    );
    let encoded = response.to_string();
    assert!(!encoded.contains("SECRET"));
    assert!(!encoded.contains("model.bin"));
    assert!(!encoded.contains("/tmp/"));
}

#[test]
fn discovery_and_metadata_use_real_mcp_protocol() {
    let mut c = Client::start("manual", 10);
    let listed = c.call("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    for (name, fields) in [
        ("video_info", vec!["url"]),
        (
            "transcribe",
            vec!["url", "language", "mode", "start_seconds", "end_seconds"],
        ),
    ] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        for key in fields {
            assert!(tool["inputSchema"]["properties"].get(key).is_some());
        }
        assert!(tool["outputSchema"].is_object());
    }
    let response = c.tool("video_info", json!({"url":URL}));
    let info = data(&response);
    assert_eq!(info["video_id"], "ZGwkmFHDMd0");
    assert_eq!(info["duration_seconds"].as_f64(), Some(1177.0));
    assert_eq!(info["captions"][0]["language"], "fr-FR");
    assert_eq!(info["captions"][0]["kind"], "manual");
    assert!(!response.to_string().contains("https://signed"));
    c.clean();
}

#[test]
fn captions_preserve_absolute_segments_and_distinguish_full_processing() {
    let mut c = Client::start("manual", 10);
    let response = c.transcript();
    let t = data(&response);
    assert_eq!(t["provenance"]["backend"], "youtube-manual-captions");
    assert_eq!(t["language"], "fr-FR");
    assert_eq!(t["segments"].as_array().unwrap().len(), 2);
    assert_eq!(t["segments"][0]["start_ms"], 839000);
    assert_eq!(t["segments"][1]["end_ms"], 1081000);
    assert_eq!(t["covered"], json!({"start_ms":839000,"end_ms":1081000}));
    assert_eq!(t["processed"], json!({"start_ms":0,"end_ms":1177000}));
    assert_eq!(t["partial_inference"], false);
    assert_eq!(t["selection"], json!({"start_ms":840000,"end_ms":1080000}));
    assert_eq!(t["untrusted_data"], true);
    assert!(!c.root.path().join("whisper-called").exists());
    c.clean();
}

#[test]
fn automatic_captions_and_whisper_fallback_have_explicit_provenance() {
    let mut c = Client::start("automatic", 10);
    assert_eq!(
        data(&c.transcript())["provenance"]["backend"],
        "youtube-auto-captions"
    );
    c.scenario("none");
    let response = c.transcript();
    let t = data(&response);
    assert_eq!(t["provenance"]["backend"], "whisper-cpp-cli");
    assert_eq!(t["language"], "fr");
    assert_eq!(t["segments"][0]["start_ms"], 840500);
    assert!(!t["warnings"].as_array().unwrap().is_empty());
    assert!(c.root.path().join("whisper-called").exists());
    c.clean();
}

#[test]
fn forced_modes_and_no_matching_interval_are_explicit() {
    let mut c = Client::start("none", 10);
    failure(
        &c.tool(
            "transcribe",
            json!({"url":URL,"mode":"captions","language":"fr"}),
        ),
        "captions_unavailable",
    );
    assert!(!c.root.path().join("whisper-called").exists());
    c.scenario("manual");
    let response = c.tool(
        "transcribe",
        json!({"url":URL,"mode":"audio","language":"fr"}),
    );
    assert_eq!(data(&response)["provenance"]["backend"], "whisper-cpp-cli");
    let response = c.tool(
        "transcribe",
        json!({"url":URL,"mode":"captions","start_seconds":100,"end_seconds":101}),
    );
    assert_eq!(data(&response)["covered"], Value::Null);
    assert!(data(&response)["segments"].as_array().unwrap().is_empty());
}

#[test]
fn hostile_urls_and_invalid_arguments_fail_before_external_execution() {
    let mut c = Client::start("manual", 10);
    for url in [
        "/etc/passwd",
        "file:///tmp/a",
        "http://youtube.com/watch?v=ZGwkmFHDMd0",
        "https://127.0.0.1/",
        "https://youtube.com.evil/watch?v=ZGwkmFHDMd0",
        "https://youtube.com@127.0.0.1/watch?v=ZGwkmFHDMd0",
        "https://youtube.com:443/watch?v=ZGwkmFHDMd0",
        "https://youtube.com/redirect?q=http://127.0.0.1",
        "https://youtube.com/watch?v=ZGwkmFHDMd0&proxy=http://localhost",
        "https://youtu.be/$(touch pwn)",
        "https://youtube.com/watch?v=short",
    ] {
        failure(
            &c.tool("video_info", json!({"url":url})),
            "invalid_arguments",
        );
    }
    for extra in [
        json!({"start_seconds":-1}),
        json!({"start_seconds":5,"end_seconds":4}),
        json!({"end_seconds":0}),
        json!({"language":"--model"}),
        json!({"language":"fr.*"}),
        json!({"start_seconds":999999}),
    ] {
        let mut args = json!({"url":URL,"mode":"auto"});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        failure(&c.tool("transcribe", args), "invalid_arguments");
    }
    for args in [
        json!({"url":URL,"mode":"oops"}),
        json!({"url":URL,"cookies":"SECRET"}),
        json!({"url":URL,"start_seconds":"840"}),
    ] {
        let response = c.tool("transcribe", args);
        assert!(
            response.get("error").is_some() || response["result"]["isError"] == true,
            "{response}"
        );
    }
    assert!(!c.root.path().join("yt-called").exists());
}

#[test]
fn provider_and_malformed_output_errors_never_trigger_fallback() {
    let mut c = Client::start("metadata_failure", 10);
    for (scenario, code) in [
        ("missing_python_package", "dependency_unavailable"),
        ("rate_limited", "provider_rate_limited"),
        ("restricted", "provider_restricted"),
        ("incomplete_catalog", "provider_restricted"),
        ("metadata_failure", "dependency_failed"),
        ("caption_failure", "dependency_failed"),
        ("malformed_caption", "invalid_output"),
        ("bad_segs", "invalid_output"),
        ("bad_utf8", "invalid_output"),
        ("untimed", "invalid_output"),
        ("private", "unsupported_video"),
        ("live", "unsupported_video"),
        ("too_long", "limit_exceeded"),
    ] {
        c.scenario(scenario);
        failure(&c.transcript(), code);
        assert!(!c.root.path().join("whisper-called").exists());
        c.clean();
    }
    for scenario in ["whisper_failure", "whisper_untimed", "whisper_no_language"] {
        c.scenario(scenario);
        let code = if scenario == "whisper_failure" {
            "dependency_failed"
        } else {
            "invalid_output"
        };
        failure(
            &c.tool("transcribe", json!({"url":URL,"mode":"audio"})),
            code,
        );
        c.clean();
    }
}

#[test]
fn timeout_and_output_limits_clean_private_workspaces() {
    let mut c = Client::start("block", 1);
    failure(&c.transcript(), "timeout");
    c.clean();
    assert_descendant_stopped(c.root.path());
    c.scenario("stdout_big");
    failure(&c.transcript(), "limit_exceeded");
    c.clean();
    c.scenario("workspace_big");
    failure(&c.transcript(), "limit_exceeded");
    c.clean();
}

fn assert_descendant_stopped(root: &Path) {
    let pid = fs::read_to_string(root.join("descendant.pid")).unwrap();
    let status = fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
    // A zombie is already stopped; the parent reaper may collect it later.
    assert!(status.is_err() || status.unwrap().split_whitespace().nth(2) == Some("Z"));
}

#[test]
fn cancellation_busy_and_eof_stop_descendants_and_cleanup() {
    let mut c = Client::start("block", 10);
    let id = c.send(
        "tools/call",
        json!({"name":"transcribe","arguments":{"url":URL}}),
    );
    c.wait_marker("descendant.pid");
    failure(&c.tool("video_info", json!({"url":URL})), "busy");
    c.notify(
        "notifications/cancelled",
        json!({"requestId":id,"reason":"test cancellation"}),
    );
    c.clean();
    assert_descendant_stopped(c.root.path());
    c.scenario("block_eof");
    fs::remove_file(c.root.path().join("descendant.pid")).unwrap();
    c.send(
        "tools/call",
        json!({"name":"transcribe","arguments":{"url":URL}}),
    );
    c.wait_marker("descendant.pid");
    c.input.take();
    let until = Instant::now() + Duration::from_secs(7);
    while c.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until, "server must stop after EOF");
        std::thread::sleep(Duration::from_millis(20));
    }
    c.clean();
    assert_descendant_stopped(c.root.path());
}

#[test]
fn downloader_local_network_attempt_is_actually_refused() {
    let mut c = Client::start("redirect", 10);
    failure(&c.transcript(), "dependency_failed");
    assert_eq!(
        fs::read_to_string(c.root.path().join("connect-denied")).unwrap(),
        "403"
    );
    c.clean();
}

#[test]
fn source_aliases_duration_bounds_and_missing_model_are_handled() {
    let mut c = Client::start("manual", 10);
    for url in [
        "https://youtu.be/ZGwkmFHDMd0",
        "https://youtube.com/shorts/ZGwkmFHDMd0",
    ] {
        assert_eq!(
            data(&c.tool("video_info", json!({"url":url})))["video_id"],
            "ZGwkmFHDMd0"
        );
    }
    failure(
        &c.tool("transcribe", json!({"url":URL,"end_seconds":1178})),
        "invalid_arguments",
    );
    failure(
        &c.tool("transcribe", json!({"url":URL,"start_seconds":1177})),
        "invalid_arguments",
    );
    fs::remove_file(c.root.path().join("model.bin")).unwrap();
    failure(
        &c.tool("transcribe", json!({"url":URL,"mode":"audio"})),
        "model_unavailable",
    );
    // Captions do not require a model.
    assert_eq!(data(&c.transcript())["language"], "fr-FR");
    c.scenario("oversize_result");
    failure(&c.transcript(), "limit_exceeded");
    c.clean();
}

#[test]
fn oversized_protocol_frame_is_discarded_without_starting_a_job() {
    let mut c = Client::start("manual", 10);
    let hostile = json!({"jsonrpc":"2.0","id":999,"method":"tools/call","params":{"name":"video_info","arguments":{"url":"x".repeat(20000)}}});
    writeln!(c.input.as_mut().unwrap(), "{hostile}").unwrap();
    let listed = c.call("tools/list", json!({}));
    assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 2);
    assert!(!c.root.path().join("yt-called").exists());
}

#[test]
fn repeated_cues_and_multilingual_tracks_preserve_truthful_timing_and_language() {
    let mut c = Client::start("repeated", 10);
    let response = c.transcript();
    assert_eq!(data(&response)["segments"].as_array().unwrap().len(), 2);
    assert_eq!(data(&response)["segments"][0]["start_ms"], 839000);
    for scenario in ["multilingual", "translated", "translated_unknown"] {
        c.scenario(scenario);
        let response = c.transcript();
        assert_eq!(data(&response)["language"], "fr");
        assert_eq!(
            data(&response)["provenance"]["translated"],
            scenario != "multilingual"
        );
    }
}
