use std::process::Command;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_gotoo-vid2txt"))
}

#[test]
fn integrated_dry_run_and_incompatible_options() {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = cli();
    let plan = cmd
        .current_dir(dir.path())
        .args([
            "transcribe",
            "missing.mp3",
            "--diarize",
            "adaptive",
            "--diarization-device",
            "cuda:0",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    let plan = String::from_utf8_lossy(&plan.stdout);
    assert!(plan.contains("dialogue-markdown"));
    assert!(plan.contains("missing.md"));
    assert!(plan.contains("adaptive"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    for extra in [
        vec!["--exporter", "json"],
        vec!["--audio-out", "audio.wav"],
        vec!["--transcript-source", "youtube"],
        vec!["--force"],
    ] {
        let result = cli()
            .current_dir(dir.path())
            .args([
                "transcribe",
                "missing.mp3",
                "--diarize",
                "simple",
                "--diarization-device",
                "cuda:0",
                "--dry-run",
            ])
            .args(extra)
            .output()
            .unwrap();
        assert!(!result.status.success());
    }
    for extra in [
        vec!["--diarize", "simple"],
        vec!["--diarization-device", "cuda:0"],
        vec!["--nemo-bin", "nemo-speech"],
    ] {
        let result = cli()
            .current_dir(dir.path())
            .args(["transcribe", "missing.mp3", "--dry-run"])
            .args(extra)
            .output()
            .unwrap();
        assert!(!result.status.success());
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[cfg(unix)]
mod unix {
    use super::cli;
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process::Command,
    };

    const ACQUISITION: &str = r#"#!/bin/sh
set -eu
printf 'acquisition\n' >> "$TRACE"
template=
while [ "$#" -gt 0 ]; do
  case "$1" in --output) template=$2; shift;; esac
  shift
done
[ -n "$template" ]
path="${template%.*}.wav"
printf 'source' > "$path"
printf '%s\n' "$path"
"#;
    const FFMPEG: &str = r#"#!/bin/sh
set -eu
printf 'normalization\n' >> "$TRACE"
for last do :; done
printf 'normalized' > "$last"
printf '%s\n' "$last" > "$WAV_PATH"
"#;
    const WHISPER: &str = r#"#!/bin/sh
set -eu
printf 'whisper\n' >> "$TRACE"
[ "$FAIL_STAGE" != whisper ] || exit 7
prefix= audio= srt=0 fine=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --output-file) prefix=$2; shift;;
    --file) audio=$2; shift;;
    -osrt) srt=1;;
    -ojf) fine=1;;
    --no-timestamps|--output-txt|--output-json) exit 8;;
  esac
  shift
done
[ -n "$prefix" ] && [ "$srt" = 1 ]
[ "$(cat "$audio")" = normalized ]
[ "$audio" -ef "$(cat "$WAV_PATH")" ]
if [ "$MODE" = adaptive ]; then [ "$fine" = 1 ]; else [ "$fine" = 0 ]; fi
cat > "$prefix.srt" <<'SRT'
1
00:00:00,000 --> 00:00:02,000
hello world
SRT
if [ "$fine" = 1 ]; then
  if [ "$FAIL_STAGE" = invalid-json ]; then
    printf '{}' > "$prefix.json"
  else
    cat > "$prefix.json" <<'JSON'
{"model":{"type":"small","multilingual":true,"vocab":51865},"transcription":[{"offsets":{"from":0,"to":2000},"text":" hello world","tokens":[{"text":" hello","offsets":{"from":0,"to":1000},"id":10,"t_dtw":-1},{"text":" world","offsets":{"from":1000,"to":2000},"id":11,"t_dtw":-1}]}]}
JSON
  fi
fi
"#;
    const NEMOTRON: &str = r#"#!/bin/sh
set -eu
printf 'nemotron\n' >> "$TRACE"
[ "$1" = diarize ]
[ "$(cat "$2")" = normalized ]
[ "$2" -ef "$(cat "$WAV_PATH")" ]
[ "$FAIL_STAGE" != nemotron ] || exit 9
for last do :; done
cat > "$last" <<'RTTM'
SPEAKER audio 1 0 1 <NA> <NA> speaker_1 <NA> <NA>
SPEAKER audio 1 1 1 <NA> <NA> speaker_2 <NA> <NA>
RTTM
"#;

    fn executable(dir: &Path, name: &str, script: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    fn command(dir: &Path, mode: &str, fail: &str) -> Command {
        let acquisition = executable(dir, "fake yt-dlp", ACQUISITION);
        let ffmpeg = executable(dir, "fake ffmpeg", FFMPEG);
        let whisper = executable(dir, "fake whisper", WHISPER);
        let nemo = executable(dir, "fake nemo", NEMOTRON);
        let model = dir.join("model.bin");
        fs::write(&model, b"model").unwrap();
        let mut cmd = cli();
        cmd.current_dir(dir)
            .env("TRACE", dir.join("trace"))
            .env("WAV_PATH", dir.join("wav-path"))
            .env("FAIL_STAGE", fail)
            .env("MODE", mode)
            .args([
                "transcribe",
                "https://www.youtube.com/watch?v=fixture",
                "--diarize",
                mode,
                "--diarization-device",
                "cuda:0",
                "--language",
                "en",
            ])
            .arg("--yt-dlp-bin")
            .arg(acquisition)
            .arg("--ffmpeg-bin")
            .arg(ffmpeg)
            .arg("--whisper-bin")
            .arg(whisper)
            .arg("--nemo-bin")
            .arg(nemo)
            .arg("--model")
            .arg(model)
            .arg("--output")
            .arg(dir.join("dialogue.md"));
        cmd
    }

    #[test]
    fn integrated_modes_call_each_stage_once_on_the_same_wav() {
        for mode in ["simple", "adaptive"] {
            let dir = tempfile::tempdir().unwrap();
            let result = command(dir.path(), mode, "").output().unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(
                fs::read_to_string(dir.path().join("trace")).unwrap(),
                "acquisition\nnormalization\nwhisper\nnemotron\n"
            );
            let dialogue = fs::read_to_string(dir.path().join("dialogue.md")).unwrap();
            if mode == "adaptive" {
                assert!(dialogue.contains("**speaker_1** [00:00:00.000 - 00:00:01.000]\n\nhello"));
                assert!(dialogue.contains("**speaker_2** [00:00:01.000 - 00:00:02.000]\n\nworld"));
            } else {
                assert!(
                    dialogue.contains("**AMBIGUOUS** [00:00:00.000 - 00:00:02.000]\n\nhello world")
                );
            }
            let wav_path = fs::read_to_string(dir.path().join("wav-path")).unwrap();
            assert!(
                !Path::new(wav_path.trim()).exists(),
                "private workspace must be removed"
            );
        }
    }

    #[test]
    fn integrated_failures_do_not_publish_or_run_later_engines() {
        for (fail, expected_trace) in [
            ("whisper", "acquisition\nnormalization\nwhisper\n"),
            ("invalid-json", "acquisition\nnormalization\nwhisper\n"),
            (
                "nemotron",
                "acquisition\nnormalization\nwhisper\nnemotron\n",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let result = command(dir.path(), "adaptive", fail).output().unwrap();
            assert!(!result.status.success(), "failure {fail} was accepted");
            assert_eq!(
                fs::read_to_string(dir.path().join("trace")).unwrap(),
                expected_trace
            );
            assert!(!dir.path().join("dialogue.md").exists());
            let wav_path = fs::read_to_string(dir.path().join("wav-path")).unwrap();
            assert!(!Path::new(wav_path.trim()).exists());
        }
    }

    #[test]
    fn existing_output_is_rejected_before_any_engine() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("dialogue.md");
        fs::write(&output, b"sentinel").unwrap();
        let result = command(dir.path(), "adaptive", "").output().unwrap();
        assert!(!result.status.success());
        assert!(!dir.path().join("trace").exists());
        assert_eq!(fs::read(&output).unwrap(), b"sentinel");
    }
}
