//! Bounded orchestration using the existing business adapters and transcript model.
use super::{
    contract::*,
    egress::Relay,
    process::{policy_command, Execution},
    Settings,
};
use crate::{
    acquisition::YtDlp,
    audio::Ffmpeg,
    domain::{Segment, Transcript},
    transcription::WhisperCppCli,
    youtube_captions::{parse_json3_preserving_cues, select_track, Kind},
};
use serde_json::Value;
use std::{path::Path, process::Command, sync::atomic::Ordering};

fn downloader(settings: &Settings, relay: &Relay) -> Command {
    let mut cmd = Command::new(&settings.yt_dlp);
    cmd.args(network_args(relay));
    cmd
}
fn network_args(relay: &Relay) -> Vec<&str> {
    vec![
        "--ignore-config",
        "--no-plugin-dirs",
        "--no-js-runtimes",
        "--no-remote-components",
        "--no-playlist",
        "--no-cache-dir",
        "--quiet",
        "--no-progress",
        "--socket-timeout",
        "10",
        "--retries",
        "0",
        "--extractor-retries",
        "0",
        "--fragment-retries",
        "0",
        "--proxy",
        &relay.address,
    ]
}
async fn run(ex: &Execution, relay: &Relay, cmd: Command) -> Result<Vec<u8>> {
    let result = ex.run(cmd).await;
    if relay.exceeded.load(Ordering::SeqCst) {
        Err(McpFailure::limit())
    } else {
        result
    }
}

pub async fn metadata(
    settings: &Settings,
    ex: &Execution,
    relay: &Relay,
    url: &str,
    id: &str,
) -> Result<(VideoInfo, Value)> {
    let mut cmd = downloader(settings, relay);
    // yt-dlp reports skipped token-restricted caption tracks only in debug
    // diagnostics for some clients. Capture (never emit) them and fail closed.
    cmd.args([
        "--verbose",
        "--skip-download",
        "--dump-single-json",
        "--",
        url,
    ]);
    let bytes = run(ex, relay, cmd).await?;
    let raw: Value = serde_json::from_slice(&bytes).map_err(|_| McpFailure::output())?;
    if raw["id"].as_str() != Some(id) {
        return Err(McpFailure::output());
    }
    if raw["availability"].as_str() != Some("public")
        || raw["is_live"].as_bool() != Some(false)
        || !matches!(raw["live_status"].as_str(), Some("not_live" | "was_live"))
    {
        return Err(McpFailure("unsupported_video"));
    }
    let duration = raw["duration"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or(McpFailure("unsupported_video"))?;
    if duration > MAX_DURATION_SECONDS as f64 {
        return Err(McpFailure::limit());
    }
    let title = raw["title"]
        .as_str()
        .filter(|v| v.len() <= 4096)
        .ok_or_else(McpFailure::output)?
        .to_owned();
    let original_language = raw["language"]
        .as_str()
        .filter(|s| valid_language(s) && *s != "auto")
        .map(str::to_owned);
    let mut captions = Vec::new();
    for (key, kind) in [
        ("subtitles", CaptionKind::Manual),
        ("automatic_captions", CaptionKind::Automatic),
    ] {
        let tracks = raw[key].as_object().ok_or_else(McpFailure::output)?;
        if tracks.len() > 256 {
            return Err(McpFailure::limit());
        }
        for (code, formats) in tracks {
            if !valid_language(code) || code == "auto" {
                continue;
            }
            let formats = formats.as_array().ok_or_else(McpFailure::output)?;
            captions.push(Caption {
                language: code.clone(),
                kind,
                json3_available: formats.iter().any(|f| f["ext"] == "json3"),
            });
        }
    }
    Ok((
        VideoInfo {
            schema_version: 1,
            video_id: id.into(),
            title,
            duration_seconds: duration,
            original_language,
            captions,
            untrusted_data: true,
        },
        raw,
    ))
}

pub async fn transcribe(
    settings: &Settings,
    ex: &Execution,
    relay: &Relay,
    req: Validated,
) -> Result<Transcription> {
    let (info, raw) = metadata(settings, ex, relay, &req.url, &req.id).await?;
    let duration_ms = (info.duration_seconds * 1000.0).round() as u64;
    let end = req.end_ms.unwrap_or(duration_ms);
    if req.start_ms >= duration_ms || end > duration_ms || end <= req.start_ms {
        return Err(McpFailure::invalid());
    }
    let mut warnings = Vec::new();
    let mut caption_track = None;
    let mut translated = None;
    let transcript = if req.mode != Mode::Audio {
        let track =
            select_track(&raw, &req.language).map_err(|_| McpFailure("captions_unsupported"))?;
        if let Some(track) = track {
            if !valid_language(&track.code) {
                return Err(McpFailure::output());
            }
            let mut cmd = downloader(settings, relay);
            cmd.args([
                "--skip-download",
                "--sub-format",
                "json3",
                "--sub-langs",
                &track.code,
                if track.kind == Kind::Manual {
                    "--write-subs"
                } else {
                    "--write-auto-subs"
                },
                "--output",
            ])
            .arg(ex.scratch.path().join("captions.%(ext)s"))
            .args(["--", &req.url]);
            run(ex, relay, cmd).await?;
            let bytes = ex.file(&format!("captions.{}.json3", track.code)).await?;
            validate_json3(&bytes, duration_ms)?;
            let effective = track.code.strip_suffix("-orig").unwrap_or(&track.code);
            let key = if track.kind == Kind::Manual {
                "subtitles"
            } else {
                "automatic_captions"
            };
            let format = raw[key][&track.code]
                .as_array()
                .and_then(|formats| formats.iter().find(|f| f["ext"] == "json3"));
            let caption_url = format
                .and_then(|f| f["url"].as_str())
                .and_then(|u| url::Url::parse(u).ok());
            translated = caption_url
                .as_ref()
                .map(|url| url.query_pairs().any(|(key, _)| key == "tlang"));
            if let Some(url) = &caption_url {
                for (_, target) in url.query_pairs().filter(|(key, _)| key == "tlang") {
                    if target != effective {
                        return Err(McpFailure::output());
                    }
                }
            }
            if translated == Some(true) {
                warnings.push(
                    "YouTube translated automatic captions; translation may contain errors".into(),
                );
            }
            if translated.is_none() {
                warnings.push("Translation status unavailable in extractor metadata".into());
            }
            let result = parse_json3_preserving_cues(&bytes, track.kind, effective)
                .map_err(|_| McpFailure::output())?;
            caption_track = Some(track.code);
            result
        } else {
            if req.mode == Mode::Captions {
                return Err(McpFailure("captions_unavailable"));
            }
            warnings.push("No matching captions in yt-dlp's reported catalog; using Whisper on the full media".into());
            audio(settings, ex, relay, &req, duration_ms).await?
        }
    } else {
        audio(settings, ex, relay, &req, duration_ms).await?
    };
    warnings.extend(transcript.warnings);
    warnings.push("Result filtering only: full source processed; boundary segments remain whole, timestamps are absolute".into());
    let segments: Vec<_> = transcript
        .segments
        .into_iter()
        .filter(|s| s.start_ms < end && s.end_ms > req.start_ms)
        .collect();
    let covered = segments
        .iter()
        .map(|s| s.start_ms)
        .min()
        .zip(segments.iter().map(|s| s.end_ms).max())
        .map(|(start_ms, end_ms)| Interval { start_ms, end_ms });
    if covered.is_none() {
        warnings.push("No timed speech segments overlap the requested interval".into());
    }
    Ok(Transcription {
        schema_version: 1,
        video_id: req.id,
        language: transcript.language.ok_or_else(McpFailure::output)?,
        provenance: Provenance {
            backend: transcript.backend,
            caption_track,
            translated,
        },
        segments,
        warnings,
        selection: Interval {
            start_ms: req.start_ms,
            end_ms: end,
        },
        processed: Interval {
            start_ms: 0,
            end_ms: duration_ms,
        },
        covered,
        partial_inference: false,
        untrusted_data: true,
    })
}

async fn audio(
    settings: &Settings,
    ex: &Execution,
    relay: &Relay,
    req: &Validated,
    duration_ms: u64,
) -> Result<Transcript> {
    let model = settings
        .model
        .clone()
        .filter(|p| p.is_file())
        .ok_or(McpFailure("model_unavailable"))?;
    let adapter = YtDlp {
        executable: settings.yt_dlp.clone().into_os_string(),
    };
    let mut extra = network_args(relay);
    extra.extend([
        "--downloader",
        "native",
        "--fixup",
        "never",
        "--max-filesize",
        "128M",
    ]);
    let cmd = policy_command(
        adapter.command(&req.url, ex.scratch.path()),
        &extra,
        Some("bestaudio[protocol=https][ext=m4a]/bestaudio[protocol=https][ext=webm]"),
    );
    let bytes = run(ex, relay, cmd).await?;
    let output = std::str::from_utf8(&bytes)
        .map_err(|_| McpFailure::output())?
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .ok_or_else(McpFailure::output)?;
    let input = Path::new(output.trim())
        .canonicalize()
        .map_err(|_| McpFailure::output())?;
    if !input.is_file() || !input.starts_with(ex.scratch.path()) {
        return Err(McpFailure::output());
    }
    if input.metadata().map_err(|_| McpFailure::output())?.len() > 128 * 1024 * 1024 {
        return Err(McpFailure::limit());
    }
    let demuxer = match input.file_name().and_then(|n| n.to_str()) {
        Some("source.m4a") => "mov",
        Some("source.webm") => "matroska,webm",
        _ => return Err(McpFailure::output()),
    };
    let wav = ex.scratch.path().join("normalized.wav");
    let original = Ffmpeg {
        executable: settings.ffmpeg.clone().into_os_string(),
    }
    .command(&input, &wav);
    let mut cmd = Command::new(original.get_program());
    cmd.args([
        "-protocol_whitelist",
        "file,pipe",
        "-f",
        demuxer,
        "-t",
        &(duration_ms as f64 / 1000.0).to_string(),
    ]);
    cmd.args(original.get_args());
    ex.run(cmd).await?;
    if !wav.is_file() {
        return Err(McpFailure::output());
    }
    let language = req.language.split('-').next().unwrap_or("auto");
    let whisper = WhisperCppCli {
        executable: settings.whisper.clone().into_os_string(),
        model,
    };
    ex.run(whisper.json_command(&wav, language, ex.scratch.path()))
        .await?;
    whisper_json(&ex.file("transcript.json").await?, duration_ms)
}

fn validate_json3(bytes: &[u8], duration_ms: u64) -> Result<()> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| McpFailure::output())?;
    let events = value["events"].as_array().ok_or_else(McpFailure::output)?;
    if events.len() > 10000 {
        return Err(McpFailure::limit());
    }
    for event in events {
        if let Some(segs) = event.get("segs") {
            let segs = segs.as_array().ok_or_else(McpFailure::output)?;
            if segs.iter().any(|s| !s["utf8"].is_string()) {
                return Err(McpFailure::output());
            }
        }
        if let Some(segs) = event["segs"].as_array() {
            if segs
                .iter()
                .any(|s| s["utf8"].as_str().is_some_and(|t| !t.trim().is_empty()))
            {
                let start = event["tStartMs"].as_u64().ok_or_else(McpFailure::output)?;
                let length = event["dDurationMs"]
                    .as_u64()
                    .filter(|d| *d > 0)
                    .ok_or_else(McpFailure::output)?;
                if start
                    .checked_add(length)
                    .is_none_or(|end| end > duration_ms)
                {
                    return Err(McpFailure::output());
                }
            }
        }
    }
    Ok(())
}

fn whisper_json(bytes: &[u8], duration_ms: u64) -> Result<Transcript> {
    let json: Value = serde_json::from_slice(bytes).map_err(|_| McpFailure::output())?;
    let language = json["result"]["language"]
        .as_str()
        .filter(|s| valid_language(s) && *s != "auto")
        .ok_or_else(McpFailure::output)?;
    let rows = json["transcription"]
        .as_array()
        .ok_or_else(McpFailure::output)?;
    if rows.len() > 10000 {
        return Err(McpFailure::limit());
    }
    let mut transcript = Transcript::new("whisper-cpp-cli", Some(language.into()), String::new());
    for row in rows {
        let start_ms = row["offsets"]["from"]
            .as_u64()
            .ok_or_else(McpFailure::output)?;
        let end_ms = row["offsets"]["to"]
            .as_u64()
            .ok_or_else(McpFailure::output)?;
        if end_ms <= start_ms || end_ms > duration_ms {
            return Err(McpFailure::output());
        }
        let text = row["text"]
            .as_str()
            .ok_or_else(McpFailure::output)?
            .trim()
            .to_owned();
        if !text.is_empty() {
            transcript.segments.push(Segment {
                start_ms,
                end_ms,
                text,
            });
        }
    }
    Ok(transcript)
}
