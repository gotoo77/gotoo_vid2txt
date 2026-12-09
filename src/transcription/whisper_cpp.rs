use super::{TimedTranscript, Transcriber};
use crate::{domain::Transcript, Result};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub struct WhisperCppCli {
    pub executable: OsString,
    pub model: PathBuf,
}

impl WhisperCppCli {
    fn command(&self, audio: &Path, language: &str, scratch: &Path) -> Command {
        self.command_format(audio, language, scratch, false)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn json_command(&self, audio: &Path, language: &str, scratch: &Path) -> Command {
        self.command_format(audio, language, scratch, true)
    }

    fn command_format(&self, audio: &Path, language: &str, scratch: &Path, json: bool) -> Command {
        let prefix = scratch.join("transcript");
        let mut cmd = Command::new(&self.executable);
        cmd.arg("--model")
            .arg(&self.model)
            .arg("--file")
            .arg(audio)
            .arg("--language")
            .arg(language)
            .arg(if json {
                "--output-json"
            } else {
                "--output-txt"
            })
            .arg("--output-file")
            .arg(prefix);
        if !json {
            cmd.arg("--no-timestamps");
        }
        cmd
    }
}

impl Transcriber for WhisperCppCli {
    fn id(&self) -> &'static str {
        "whisper-cpp-cli"
    }

    fn preflight(&self) -> Result<()> {
        if !self.model.is_file() {
            return Err(format!("model not found: {}", self.model.display()).into());
        }
        Ok(())
    }

    fn protected_paths(&self) -> Vec<&Path> {
        vec![self.model.as_path()]
    }

    fn transcribe_timed(
        &self,
        audio: &Path,
        language: &str,
        scratch: &Path,
        adaptive: bool,
    ) -> Result<TimedTranscript> {
        let prefix = scratch.join("transcript");
        let mut cmd = Command::new(&self.executable);
        cmd.arg("--model")
            .arg(&self.model)
            .arg("--file")
            .arg(audio)
            .arg("--language")
            .arg(language)
            .arg("-osrt")
            .arg("--output-file")
            .arg(&prefix);
        if adaptive {
            cmd.arg("-ojf");
        }
        // Do not leak private transcript text through child output.
        let status = cmd.stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        if !status.success() {
            return Err(format!("whisper.cpp timed transcription failed ({status})").into());
        }
        let srt = prefix.with_extension("srt");
        let fine_json = adaptive.then(|| prefix.with_extension("json"));
        if !srt.is_file() || fine_json.as_ref().is_some_and(|path| !path.is_file()) {
            return Err("whisper.cpp did not produce the requested timed artifacts".into());
        }
        Ok(TimedTranscript { srt, fine_json })
    }

    fn transcribe(&self, audio: &Path, language: &str, scratch: &Path) -> Result<Transcript> {
        let mut cmd = self.command(audio, language, scratch);
        if crate::pipeline::web_events_enabled() {
            cmd.arg("--print-progress");
        }
        let status = cmd.status()?;
        if !status.success() {
            return Err(format!("whisper.cpp transcription failed ({status})").into());
        }
        let text = fs::read_to_string(scratch.join("transcript.txt"))?;
        // Text-only v0 contract: future structured backends may provide real segments.
        let mut transcript = Transcript::new(
            self.id(),
            (language != "auto").then(|| language.to_owned()),
            text,
        );
        if transcript.text.trim().is_empty() {
            transcript
                .warnings
                .push("empty transcript (possibly silence)".to_owned());
        }
        Ok(transcript)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whisper_arguments_include_model_and_language() {
        let cmd = WhisperCppCli {
            executable: "whisper-cli".into(),
            model: "model.bin".into(),
        }
        .command(Path::new("audio.wav"), "fr", Path::new("/tmp"));
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert!(args
            .windows(2)
            .any(|a| a[0] == "--model" && a[1] == "model.bin"));
        assert!(args
            .windows(2)
            .any(|a| a[0] == "--language" && a[1] == "fr"));
        assert!(args.contains(&"--output-txt".into()));
    }
}
