//! Backend contract independent from whisper.cpp, ONNX, cloud APIs and MCP.
mod whisper_cpp;
use crate::{domain::Transcript, Result};
use std::path::{Path, PathBuf};
pub use whisper_cpp::WhisperCppCli;

/// Private-workspace artifacts for the optional diarization path.
/// The extended JSON, when requested, must use the qualified Whisper schema.
pub struct TimedTranscript {
    pub srt: PathBuf,
    pub fine_json: Option<PathBuf>,
}

pub trait Transcriber: Send + Sync {
    fn id(&self) -> &'static str;
    /// Validate engine-specific requirements before acquisition or decoding.
    fn preflight(&self) -> Result<()> {
        Ok(())
    }
    /// Paths used by this adapter that must never become output paths.
    fn protected_paths(&self) -> Vec<&Path> {
        Vec::new()
    }
    fn transcribe(&self, audio: &Path, language: &str, scratch: &Path) -> Result<Transcript>;

    /// Optional timestamped inference, invoked only for integrated diarization.
    /// Backends that do not implement this contract must fail explicitly.
    fn transcribe_timed(
        &self,
        _audio: &Path,
        _language: &str,
        _scratch: &Path,
        _adaptive: bool,
    ) -> Result<TimedTranscript> {
        Err("selected transcriber does not support timed diarization inputs".into())
    }
}
