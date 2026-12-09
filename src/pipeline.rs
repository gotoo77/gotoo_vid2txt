//! Small orchestration layer: business stages, timing and error propagation.
use crate::{
    acquisition::Acquisition,
    audio::AudioDecoder,
    domain::{Job, Source, Transcript},
    export::Exporter,
    output::{write_outputs, write_transcript, OutputTargets},
    transcription::Transcriber,
    Result,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// Opt-in local Web progress protocol. Ordinary CLI and MCP output is unchanged.
pub fn web_events_enabled() -> bool {
    std::env::var_os("GOTOO_VID2TXT_WEB_EVENTS").as_deref() == Some(std::ffi::OsStr::new("1"))
}

/// Emit a fixed stage marker, never media metadata or transcript text.
pub fn emit_web_stage(stage: &str) {
    if web_events_enabled() {
        eprintln!("GOTOO_WEB_STAGE {stage}");
    }
}

// Do not rely on the caller's umask: tempfile defaults to 0o777 for directories.
pub(crate) fn private_workspace() -> Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("gotoo-vid2txt-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir()?)
}

#[cfg(all(test, unix))]
mod workspace_tests {
    use super::private_workspace;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn scratch_is_never_accessible_to_group_or_others() {
        let workspace = private_workspace().unwrap();
        let mode = workspace.path().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
}

#[derive(Debug)]
pub struct StageTimings {
    pub acquisition: Duration,
    pub decoding: Duration,
    pub transcription: Duration,
    pub publication: Duration,
    pub total: Duration,
}

#[derive(Debug)]
pub struct RunReport {
    pub transcript: Transcript,
    pub timings: StageTimings,
}

/// Explicit options for the optional single-output dialogue workflow.
pub struct DiarizationOptions<'a> {
    pub adaptive: bool,
    pub executable: &'a Path,
    pub device: &'a str,
}

impl DiarizationOptions<'_> {
    pub fn validate(&self) -> Result<()> {
        if self.device.trim().is_empty() || self.device.starts_with('-') {
            return Err("explicit valid device required for NeMo Speech".into());
        }
        if self.executable.as_os_str().is_empty() {
            return Err("empty NeMo Speech executable".into());
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct DiarizedRunReport {
    pub timings: StageTimings,
    pub diarization: Duration,
}

pub struct Pipeline<A, D, T, E> {
    pub acquisition: A,
    pub decoder: D,
    pub transcriber: T,
    pub exporter: E,
}

impl<A: Acquisition, D: AudioDecoder, T: Transcriber, E: Exporter> Pipeline<A, D, T, E> {
    fn prepare_outputs(&self, job: &Job, extra_protected: &[&Path]) -> Result<OutputTargets> {
        if job.language.trim().is_empty() || job.language.starts_with('-') {
            return Err("invalid language".into());
        }
        self.transcriber.preflight()?;
        let source_path = match &job.source {
            Source::Local(file) => Some(file.as_path()),
            Source::Url(_) => None,
        };
        let mut protected: Vec<&Path> = self.transcriber.protected_paths();
        protected.extend_from_slice(extra_protected);
        if let Some(source) = source_path {
            protected.push(source);
        }
        // Preflight: refuse unsafe outputs before triggering any external command.
        OutputTargets::prepare(
            &job.output,
            job.audio_output.as_deref(),
            job.force,
            &protected,
        )
    }

    fn prepare_audio(
        &self,
        source: &Source,
        scratch: &Path,
        wav: &Path,
    ) -> Result<(Duration, Duration)> {
        let start = Instant::now();
        emit_web_stage("acquisition");
        let input = self.acquisition.acquire(source, scratch)?;
        let acquisition = start.elapsed();
        let start = Instant::now();
        emit_web_stage("normalization");
        self.decoder.normalize(&input, wav)?;
        Ok((acquisition, start.elapsed()))
    }

    pub fn run(&self, job: &Job) -> Result<RunReport> {
        let outputs = self.prepare_outputs(job, &[])?;
        let started = Instant::now();
        let scratch = private_workspace()?;
        let wav = scratch.path().join("normalized.wav");
        let (acquisition, decoding) = self.prepare_audio(&job.source, scratch.path(), &wav)?;

        let start = Instant::now();
        emit_web_stage("whisper");
        let transcript = self
            .transcriber
            .transcribe(&wav, &job.language, scratch.path())?;
        let transcription = start.elapsed();
        if transcript.schema_version != 1 || transcript.backend != self.transcriber.id() {
            return Err("transcriber returned an incompatible result".into());
        }
        let start = Instant::now();
        emit_web_stage("export");
        let bytes = self.exporter.render(&transcript)?;
        write_outputs(&bytes, &wav, &outputs)?;
        let publication = start.elapsed();

        Ok(RunReport {
            transcript,
            timings: StageTimings {
                acquisition,
                decoding,
                transcription,
                publication,
                total: started.elapsed(),
            },
        })
    }

    /// Run one acquisition, one normalization, one timed transcription and one
    /// diarization, sequentially. Publish only one Markdown output on success.
    pub fn run_diarized(
        &self,
        job: &Job,
        options: &DiarizationOptions<'_>,
    ) -> Result<DiarizedRunReport> {
        options.validate()?;
        if job.audio_output.is_some() || job.force || self.exporter.id() != "txt" {
            return Err("integrated diarization requires a single Markdown output (no --audio-out, --force or JSON exporter)".into());
        }
        let outputs = self.prepare_outputs(job, &[options.executable])?;
        let started = Instant::now();
        let scratch = private_workspace()?;
        let wav = scratch.path().join("normalized.wav");
        let (acquisition, decoding) = self.prepare_audio(&job.source, scratch.path(), &wav)?;

        let start = Instant::now();
        emit_web_stage("whisper");
        let timed = self.transcriber.transcribe_timed(
            &wav,
            &job.language,
            scratch.path(),
            options.adaptive,
        )?;
        let transcription = start.elapsed();
        if options.adaptive != timed.fine_json.is_some() {
            return Err("transcriber returned incompatible timed artifacts".into());
        }
        let start = Instant::now();
        emit_web_stage("diarization");
        let bytes = crate::diarization::render_from_files(
            &wav,
            &timed.srt,
            timed.fine_json.as_deref(),
            options.executable,
            options.device,
        )?;
        let diarization = start.elapsed();

        let start = Instant::now();
        emit_web_stage("export");
        write_transcript(&bytes, &outputs)?;
        let publication = start.elapsed();
        Ok(DiarizedRunReport {
            timings: StageTimings {
                acquisition,
                decoding,
                transcription,
                publication,
                total: started.elapsed(),
            },
            diarization,
        })
    }
}
