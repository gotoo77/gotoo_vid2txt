use clap::{Args, Parser, Subcommand, ValueEnum};
use gotoo_vid2txt::{
    config::{AudioBackend, Config, ExportBackend, Overrides, SourceBackend, TranscriptionBackend},
    diarization,
    domain::{Job, Source},
    export::{Exporter, Json, PlainText},
    output::{write_transcript, OutputTargets},
    pipeline::{emit_web_stage, DiarizationOptions, StageTimings},
    registry::{build, validate_source},
    youtube_captions::{is_youtube_url, try_transcript},
    Result,
};
use std::{
    path::{Path, PathBuf},
    process::{self, Command},
    time::Instant,
};

#[derive(Parser)]
#[command(
    name = "gotoo-vid2txt",
    version,
    about = "Configurable, local-first media transcription"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Process a local media file or supported URL.
    Transcribe(TranscribeArgs),
    /// Inspect pipeline selection and requirements, without processing media.
    Doctor(DoctorArgs),
    /// Attribute speakers to an existing SRT using its matching local audio.
    Diarize(DiarizeArgs),
}

#[derive(Args)]
struct DiarizeArgs {
    /// Local audio file matching the SRT time base.
    audio: PathBuf,
    #[arg(long)]
    transcript: PathBuf,
    #[arg(long)]
    output: PathBuf,
    /// Reuse existing speaker intervals instead of running inference.
    #[arg(long, conflicts_with = "device")]
    rttm: Option<PathBuf>,
    #[arg(long, required_unless_present = "rttm")]
    device: Option<String>,
    #[arg(long, default_value = "nemo-speech")]
    nemo_bin: PathBuf,
    /// Opt in to adaptive fusion with matching whisper.cpp extended JSON (-ojf).
    #[arg(long)]
    fine_json: Option<PathBuf>,
}

#[derive(Args, Default)]
struct BackendArgs {
    /// Config TOML (if omitted, built-in defaults; no implicit config search).
    #[arg(long)]
    config: Option<PathBuf>,
    /// Acquisition selection: auto, local, yt-dlp.
    #[arg(long, value_enum)]
    source: Option<SourceBackend>,
    /// Decoder/normalizer selection: ffmpeg or wav-pcm16.
    #[arg(long, value_enum)]
    audio: Option<AudioBackend>,
    /// Speech-to-text engine (currently whisper-cpp).
    #[arg(long, value_enum)]
    transcriber: Option<TranscriptionBackend>,
    /// Output renderer (txt or json).
    #[arg(long, alias = "format", value_enum)]
    exporter: Option<ExportBackend>,
    /// whisper.cpp model file (mandatory for execution).
    #[arg(long)]
    model: Option<PathBuf>,
    #[arg(long)]
    yt_dlp_bin: Option<PathBuf>,
    #[arg(long)]
    ffmpeg_bin: Option<PathBuf>,
    #[arg(long)]
    whisper_bin: Option<PathBuf>,
}

impl BackendArgs {
    fn load(&self) -> Result<Config> {
        let mut c = Config::load(self.config.as_deref())?;
        c.apply(Overrides {
            source: self.source,
            audio: self.audio,
            transcriber: self.transcriber,
            exporter: self.exporter,
            model: self.model.clone(),
            yt_dlp_bin: self.yt_dlp_bin.clone(),
            ffmpeg_bin: self.ffmpeg_bin.clone(),
            whisper_bin: self.whisper_bin.clone(),
        });
        Ok(c)
    }
}

#[derive(Args)]
struct DoctorArgs {
    #[command(flatten)]
    backend: BackendArgs,
    /// Optional input: only inspect the acquisition route needed for this input.
    #[arg(long)]
    input: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum TranscriptSource {
    Auto,
    Youtube,
    Whisper,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum DiarizationMode {
    Simple,
    Adaptive,
}

#[derive(Args)]
struct TranscribeArgs {
    /// Local media file or HTTP(S) URL.
    input: String,
    #[command(flatten)]
    backend: BackendArgs,
    #[arg(long)]
    output: Option<PathBuf>,
    #[arg(long, default_value = "auto")]
    language: String,
    /// Preferred transcription source: auto (captions first), youtube or whisper.
    #[arg(long, value_enum, default_value_t = TranscriptSource::Auto)]
    transcript_source: TranscriptSource,
    #[arg(long)]
    audio_out: Option<PathBuf>,
    #[arg(long)]
    force: bool,
    /// Produce a single speaker-attributed Markdown dialogue using Whisper and Nemotron.
    #[arg(long, value_enum, requires = "diarization_device")]
    diarize: Option<DiarizationMode>,
    /// Explicit NeMo Speech device, e.g. cuda:0.
    #[arg(long, requires = "diarize")]
    diarization_device: Option<String>,
    /// NeMo Speech executable (default: nemo-speech).
    #[arg(long, requires = "diarize")]
    nemo_bin: Option<PathBuf>,
    /// Print the effective pipeline; never download or create outputs.
    #[arg(long)]
    dry_run: bool,
}

fn output_name(source: &Source, extension: &str) -> PathBuf {
    let stem = match source {
        Source::Local(path) => path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("transcription"),
        Source::Url(_) => "transcription",
    };
    PathBuf::from(format!("{stem}.{extension}"))
}

fn print_plan(
    config: &Config,
    source: &Source,
    output: &Path,
    audio_output: Option<&Path>,
    diarization: Option<&DiarizationOptions<'_>>,
) -> Result<()> {
    let p = &config.profile.default;
    let acquisition = validate_source(p.source, source)?;
    println!("Acquisition : {acquisition}");
    println!("Audio       : {:?}", p.audio);
    println!("Transcriber : {:?}", p.transcriber);
    if let Some(options) = diarization {
        println!(
            "Diarization : Nemotron ({}, {})",
            if options.adaptive {
                "adaptive"
            } else {
                "simple"
            },
            options.device
        );
        println!("Exporter    : dialogue-markdown");
        println!("Transcript source: Whisper (timestamps, captions bypassed)");
    } else {
        println!("Exporter    : {:?}", p.exporter);
    }
    println!("Transcript  : {}", output.display());
    if let Some(audio) = audio_output {
        println!("Audio output: {}", audio.display());
    }
    println!("Note: no fallback, model download, or network access is performed by dry-run.");
    Ok(())
}

fn check_program(program: &Path, flag: &str, name: &str) -> Result<()> {
    let result = Command::new(program).arg(flag).output()?;
    if !result.status.success() && result.stdout.is_empty() && result.stderr.is_empty() {
        return Err(format!("{name}: command did not respond successfully").into());
    }
    println!("[responds] {name}: {}", program.display());
    Ok(())
}

fn doctor(args: DoctorArgs) -> Result<()> {
    let config = args.backend.load()?;
    let p = &config.profile.default;
    let uses_url = match args.input.as_deref() {
        Some(v) => validate_source(p.source, &Source::parse(v))? == "yt-dlp",
        None => p.source != SourceBackend::Local,
    };
    if uses_url {
        check_program(&config.backends.yt_dlp.binary, "--version", "yt-dlp")?;
    }
    if p.audio == AudioBackend::Ffmpeg {
        check_program(&config.backends.ffmpeg.binary, "-version", "ffmpeg")?;
    } else {
        println!("[native] wav-pcm16 decoder; accepts strictly canonical 16k mono PCM16 WAV");
    }
    match p.transcriber {
        TranscriptionBackend::WhisperCpp => {
            let model = config
                .backends
                .whisper_cpp
                .model
                .as_ref()
                .ok_or("missing whisper_cpp model (provide --model or TOML configuration)")?;
            if !model.is_file() {
                return Err(format!("model not found: {}", model.display()).into());
            }
            check_program(
                config
                    .backends
                    .whisper_cpp
                    .binary
                    .as_deref()
                    .unwrap_or_else(|| Path::new("whisper-cli")),
                "--help",
                "whisper-cli",
            )?;
        }
    }
    println!("[selected] exporter {:?}", p.exporter);
    println!(
        "Doctor checks only program responsiveness and model presence, not inference accuracy."
    );
    Ok(())
}

fn transcribe(args: TranscribeArgs) -> Result<()> {
    let config = args.backend.load()?;
    let source = Source::parse(&args.input);
    let p = &config.profile.default;
    validate_source(p.source, &source)?;
    let diarization = if let Some(mode) = args.diarize {
        if args.transcript_source == TranscriptSource::Youtube
            || args.audio_out.is_some()
            || args.force
            || p.exporter != ExportBackend::Txt
        {
            return Err("--diarize requires Whisper, a single Markdown output and no --force (incompatible with YouTube captions, --audio-out or JSON exporter)".into());
        }
        let options = DiarizationOptions {
            adaptive: mode == DiarizationMode::Adaptive,
            executable: args
                .nemo_bin
                .as_deref()
                .unwrap_or_else(|| Path::new("nemo-speech")),
            device: args
                .diarization_device
                .as_deref()
                .ok_or("missing diarization device")?,
        };
        options.validate()?;
        Some(options)
    } else {
        None
    };
    let extension = if diarization.is_some() {
        "md"
    } else {
        p.exporter.extension()
    };
    let output = args
        .output
        .unwrap_or_else(|| output_name(&source, extension));
    if args.dry_run {
        return print_plan(
            &config,
            &source,
            &output,
            args.audio_out.as_deref(),
            diarization.as_ref(),
        );
    }
    if args.language.trim().is_empty() || args.language.starts_with('-') {
        return Err("invalid language".into());
    }
    if args.transcript_source == TranscriptSource::Youtube
        && (!matches!(&source, Source::Url(_))
            || !is_youtube_url(&args.input)
            || args.audio_out.is_some())
    {
        return Err(
            "--transcript-source youtube requires a YouTube URL without --audio-out".into(),
        );
    }
    let captions_first = diarization.is_none()
        && args.transcript_source != TranscriptSource::Whisper
        && args.audio_out.is_none()
        && matches!(&source, Source::Url(_))
        && is_youtube_url(&args.input);
    if captions_first {
        // Preflight output safety before any external command, even with no model.
        let protected: Vec<&Path> = config
            .backends
            .whisper_cpp
            .model
            .as_deref()
            .into_iter()
            .collect();
        let targets = OutputTargets::prepare(&output, None, args.force, &protected)?;
        let started = Instant::now();
        emit_web_stage("captions");
        if let Some(transcript) =
            try_transcript(&config.backends.yt_dlp.binary, &args.input, &args.language)?
        {
            emit_web_stage("export");
            let bytes = match p.exporter {
                ExportBackend::Txt => PlainText.render(&transcript)?,
                ExportBackend::Json => Json.render(&transcript)?,
            };
            write_transcript(&bytes, &targets)?;
            eprintln!(
                "Completed: {} characters via {} in {:?} (Whisper not used)",
                transcript.text.chars().count(),
                transcript.backend,
                started.elapsed()
            );
            return Ok(());
        }
        if args.transcript_source == TranscriptSource::Youtube {
            return Err("No matching YouTube captions available".into());
        }
        eprintln!("No matching YouTube captions: falling back to Whisper");
    }
    let job = Job {
        source,
        language: args.language,
        output,
        audio_output: args.audio_out,
        force: args.force,
    };
    let pipeline = build(&config)?;
    if let Some(options) = diarization {
        let report = pipeline.run_diarized(&job, &options)?;
        let StageTimings {
            acquisition,
            decoding,
            transcription,
            publication,
            total,
        } = report.timings;
        eprintln!("Completed dialogue: acquisition={acquisition:?}, audio={decoding:?}, whisper={transcription:?}, diarization={:?}, export={publication:?}, total={total:?}", report.diarization);
        return Ok(());
    }
    let report = pipeline.run(&job)?;
    let StageTimings {
        acquisition,
        decoding,
        transcription,
        publication,
        total,
    } = report.timings;
    eprintln!(
        "Completed: {} characters; acquisition={acquisition:?}, audio={decoding:?}, inference={transcription:?}, export={publication:?}, total={total:?}",
        report.transcript.text.chars().count()
    );
    Ok(())
}

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Commands::Transcribe(args) => transcribe(args),
        Commands::Doctor(args) => doctor(args),
        Commands::Diarize(args) => diarization::run_with_fine(
            &args.audio,
            &args.transcript,
            &args.output,
            args.rttm.as_deref(),
            &args.nemo_bin,
            args.device.as_deref(),
            args.fine_json.as_deref(),
        ),
    };
    if let Err(err) = result {
        eprintln!("error: {err}");
        process::exit(1);
    }
}
