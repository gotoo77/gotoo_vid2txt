#[cfg(target_os = "linux")]
#[path = "web_support/cache.rs"]
mod web_cache;

#[cfg(target_os = "linux")]
mod linux {
    use super::web_cache::{Cache, Entry};
    use axum::{
        extract::{DefaultBodyLimit, Request, State},
        http::{header, HeaderMap, HeaderValue, Method, StatusCode},
        middleware::{self, Next},
        response::{Html, IntoResponse, Response},
        routing::{get, post},
        Json, Router,
    };
    use clap::Parser;
    use gotoo_vid2txt::config::Overrides;
    use nix::{
        sys::signal::{killpg, Signal},
        unistd::Pid,
    };
    use serde::{Deserialize, Serialize};
    use std::{
        fs::File,
        io::Read,
        os::unix::{fs::PermissionsExt, process::CommandExt},
        path::PathBuf,
        process::{Command, Stdio},
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };
    use tokio::io::AsyncReadExt;
    use tokio_util::sync::CancellationToken;
    use url::Url;

    const PORT: u16 = 8780;
    const MAX_TEXT: u64 = 4 * 1024 * 1024;
    const TIMEOUT: Duration = Duration::from_secs(30 * 60);

    #[derive(Parser, Debug)]
    #[command(about = "Local-only web UI for gotoo-vid2txt (Linux/WSL)")]
    struct Settings {
        #[arg(long)]
        cli_bin: Option<PathBuf>,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        yt_dlp_bin: Option<PathBuf>,
        #[arg(long)]
        ffmpeg_bin: Option<PathBuf>,
        #[arg(long)]
        whisper_bin: Option<PathBuf>,
        #[arg(long)]
        model: Option<PathBuf>,
        /// Private persistent cache directory (default: XDG_CACHE_HOME or ~/.cache).
        #[arg(long)]
        cache_dir: Option<PathBuf>,
        /// Enable Web diarization on this explicitly configured NeMo device.
        #[arg(long)]
        diarization_device: Option<String>,
        /// Trusted local NeMo executable (defaults to nemo-speech).
        #[arg(long, requires = "diarization_device")]
        nemo_bin: Option<PathBuf>,
    }

    #[derive(Clone, Copy, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Mode {
        Auto,
        Youtube,
        Whisper,
    }

    impl Mode {
        fn as_str(self) -> &'static str {
            match self {
                Self::Auto => "auto",
                Self::Youtube => "youtube",
                Self::Whisper => "whisper",
            }
        }
    }

    #[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Diarization {
        #[default]
        None,
        Simple,
        Adaptive,
    }

    impl Diarization {
        fn as_str(self) -> &'static str {
            match self {
                Self::None => "none",
                Self::Simple => "simple",
                Self::Adaptive => "adaptive",
            }
        }

        fn enabled(self) -> bool {
            self != Self::None
        }
    }

    #[derive(Clone, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Submission {
        url: String,
        language: String,
        mode: Mode,
        #[serde(default)]
        diarization: Diarization,
        #[serde(default)]
        refresh: bool,
    }

    #[derive(Clone, Serialize)]
    #[serde(tag = "state", rename_all = "snake_case")]
    enum JobStatus {
        Idle,
        Running,
        Done { text: String },
        Failed { message: &'static str },
        Cancelled,
    }

    #[derive(Clone, Serialize)]
    struct StageRecord {
        stage: &'static str,
        duration_ms: u64,
        at_ms: u64,
    }

    #[derive(Serialize)]
    struct Snapshot {
        #[serde(flatten)]
        status: JobStatus,
        job_id: u64,
        mode: &'static str,
        diarization: &'static str,
        diarization_available: bool,
        captions_possible: bool,
        stage: &'static str,
        elapsed_ms: u64,
        stage_elapsed_ms: u64,
        last_activity_ms: Option<u64>,
        history: Vec<StageRecord>,
        percent: Option<u8>,
        cuda: bool,
        cancelling: bool,
        cache_state: &'static str,
        cache_saved: Option<bool>,
        cache_original_ms: Option<u64>,
        cache_created_unix: Option<u64>,
    }

    struct Job {
        status: JobStatus,
        id: u64,
        mode: &'static str,
        diarization: &'static str,
        diarization_available: bool,
        captions_possible: bool,
        started: Instant,
        stage_started: Instant,
        last_activity: Option<Instant>,
        finished: Option<Instant>,
        stage: &'static str,
        history: Vec<StageRecord>,
        percent: Option<u8>,
        cuda: bool,
        cancel: CancellationToken,
        cache_state: &'static str,
        cache_saved: Option<bool>,
        cache_original_ms: Option<u64>,
        cache_created_unix: Option<u64>,
    }

    fn millis(duration: Duration) -> u64 {
        u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Event {
        Stage(&'static str),
        Progress(u8),
        Cuda,
    }

    fn parse_event(line: &[u8]) -> Option<Event> {
        let line = std::str::from_utf8(line).ok()?.trim();
        if let Some(stage) = line.strip_prefix("GOTOO_WEB_STAGE ") {
            return Some(Event::Stage(match stage {
                "captions" => "captions",
                "acquisition" => "acquisition",
                "normalization" => "normalization",
                "whisper" => "whisper",
                "diarization" => "diarization",
                "export" => "export",
                _ => return None,
            }));
        }
        if let Some(value) = line.strip_prefix("whisper_print_progress_callback: progress =") {
            let percent = value.trim().strip_suffix('%')?.trim().parse::<u8>().ok()?;
            return (percent <= 100).then_some(Event::Progress(percent));
        }
        if let Some(device) = line
            .strip_prefix("whisper_backend_init_gpu: using CUDA")
            .and_then(|v| v.strip_suffix(" backend"))
        {
            return device.parse::<u8>().ok().map(|_| Event::Cuda);
        }
        None
    }

    impl Job {
        fn new(id: u64, mode: &'static str) -> Self {
            let now = Instant::now();
            Self {
                status: JobStatus::Running,
                id,
                mode,
                diarization: "none",
                diarization_available: false,
                captions_possible: mode != "whisper",
                started: now,
                stage_started: now,
                last_activity: None,
                finished: None,
                stage: "preparation",
                history: Vec::new(),
                percent: None,
                cuda: false,
                cancel: CancellationToken::new(),
                cache_state: "checking",
                cache_saved: None,
                cache_original_ms: None,
                cache_created_unix: None,
            }
        }

        fn snapshot(&self) -> Snapshot {
            let now = self.finished.unwrap_or_else(Instant::now);
            Snapshot {
                status: self.status.clone(),
                job_id: self.id,
                mode: self.mode,
                diarization: self.diarization,
                diarization_available: self.diarization_available,
                captions_possible: self.captions_possible,
                stage: self.stage,
                elapsed_ms: millis(now.duration_since(self.started)),
                stage_elapsed_ms: millis(now.duration_since(self.stage_started)),
                last_activity_ms: self
                    .last_activity
                    .map(|t| millis(t.duration_since(self.started))),
                history: self.history.clone(),
                percent: self.percent,
                cuda: self.cuda,
                cancelling: matches!(self.status, JobStatus::Running) && self.cancel.is_cancelled(),
                cache_state: self.cache_state,
                cache_saved: self.cache_saved,
                cache_original_ms: self.cache_original_ms,
                cache_created_unix: self.cache_created_unix,
            }
        }

        fn observe(&mut self, event: Event) {
            let now = Instant::now();
            match event {
                Event::Stage(next)
                    if matches!(
                        (self.stage, next),
                        ("preparation", "captions" | "acquisition")
                            | ("captions", "acquisition" | "export")
                            | ("acquisition", "normalization")
                            | ("normalization", "whisper")
                            | ("whisper", "export" | "diarization")
                            | ("diarization", "export")
                    ) && (next != "diarization" || self.diarization != "none")
                        && (self.stage != "whisper"
                            || next != "export"
                            || self.diarization == "none") =>
                {
                    self.history.push(StageRecord {
                        stage: self.stage,
                        duration_ms: millis(now.duration_since(self.stage_started)),
                        at_ms: millis(now.duration_since(self.started)),
                    });
                    self.stage = next;
                    self.stage_started = now;
                    self.percent = None;
                }
                Event::Progress(value)
                    if self.stage == "whisper" && self.percent.is_none_or(|old| value > old) =>
                {
                    self.percent = Some(value);
                }
                Event::Cuda if self.stage == "whisper" && !self.cuda => self.cuda = true,
                _ => return,
            }
            self.last_activity = Some(now);
        }
    }

    struct App {
        settings: Settings,
        cli: PathBuf,
        status: Mutex<Job>,
        cache: Option<Cache>,
    }

    fn canonical_url(raw: &str) -> Option<String> {
        let u = Url::parse(raw.trim()).ok()?;
        if u.scheme() != "https"
            || !u.username().is_empty()
            || u.password().is_some()
            || u.port().is_some()
        {
            return None;
        }
        if u.host_str() == Some("www.facebook.com") {
            let id = u.path().strip_prefix("/reel/")?;
            if id.is_empty() || id.len() > 32 || !id.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let canonical = format!("https://www.facebook.com/reel/{id}");
            // Url normalizes default ports, dot segments, case and controls.
            // Facebook v0.1 accepts only the exact raw spelling: no variants
            // (including empty query/fragment or credentials) reach yt-dlp.
            return (raw == canonical).then_some(canonical);
        }
        if u.host_str() == Some("www.instagram.com") {
            let id = u.path().strip_prefix("/reels/")?.strip_suffix('/')?;
            if id.len() != 11
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return None;
            }
            let canonical = format!("https://www.instagram.com/reels/{id}/");
            return (raw == canonical).then_some(canonical);
        }
        let id = match (u.host_str()?, u.path()) {
            ("youtube.com" | "www.youtube.com" | "m.youtube.com", "/watch") => {
                let mut ids = u.query_pairs().filter(|(k, _)| k == "v");
                let id = ids.next()?.1.into_owned();
                if ids.next().is_some() {
                    return None;
                }
                id
            }
            ("youtu.be", path) => path.strip_prefix('/')?.to_owned(),
            ("youtube.com" | "www.youtube.com" | "m.youtube.com", path) => {
                path.strip_prefix("/shorts/")?.to_owned()
            }
            _ => return None,
        };
        if id.len() != 11
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return None;
        }
        Some(format!("https://www.youtube.com/watch?v={id}"))
    }

    fn valid_language(lang: &str) -> bool {
        matches!(lang, "auto" | "fr" | "en" | "es" | "de" | "it" | "pt")
    }

    fn trusted_host(host: &str) -> bool {
        matches!(host, "localhost:8780" | "127.0.0.1:8780")
    }

    fn trusted_origin(host: &str, origin: Option<&str>) -> bool {
        trusted_host(host) && origin.is_some_and(|o| o == format!("http://{host}"))
    }

    async fn local_only(req: Request, next: Next) -> Response {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let origin = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok());
        if !trusted_host(host) || (req.method() == Method::POST && !trusted_origin(host, origin)) {
            return (StatusCode::FORBIDDEN, "Origine locale requise").into_response();
        }
        let mut response = next.run(req).await;
        let headers = response.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"),
        );
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        response
    }

    async fn start(State(app): State<Arc<App>>, Json(req): Json<Submission>) -> Response {
        let Some(url) = canonical_url(&req.url) else {
            return (
                StatusCode::BAD_REQUEST,
                "URL HTTPS YouTube, Facebook Reels ou Instagram Reels invalide",
            )
                .into_response();
        };
        if req.diarization.enabled() {
            if app.settings.diarization_device.is_none() {
                return (
                    StatusCode::BAD_REQUEST,
                    "Diarisation non configuree sur ce serveur",
                )
                    .into_response();
            }
            if matches!(req.mode, Mode::Youtube) {
                return (
                    StatusCode::BAD_REQUEST,
                    "La diarisation exige Whisper, pas les sous-titres seuls",
                )
                    .into_response();
            }
        }
        let youtube = url.starts_with("https://www.youtube.com/");
        if !youtube && matches!(req.mode, Mode::Youtube) {
            return (
                StatusCode::BAD_REQUEST,
                "Sous-titres seuls disponibles sur YouTube ; utiliser Whisper ou Auto pour Facebook et Instagram",
            )
                .into_response();
        }
        if !valid_language(&req.language) {
            return (StatusCode::BAD_REQUEST, "Langue non prise en charge").into_response();
        }
        let (id, cancel) = {
            let mut job = app.status.lock().expect("job status");
            if matches!(job.status, JobStatus::Running) {
                return (StatusCode::CONFLICT, "Un traitement est deja en cours").into_response();
            }
            let id = job.id.checked_add(1).expect("job id exhausted");
            let mode = if req.diarization.enabled() {
                "whisper"
            } else {
                req.mode.as_str()
            };
            *job = Job::new(id, mode);
            job.diarization = req.diarization.as_str();
            job.diarization_available = app.settings.diarization_device.is_some();
            job.captions_possible =
                youtube && !req.diarization.enabled() && !matches!(req.mode, Mode::Whisper);
            (id, job.cancel.clone())
        };
        tokio::spawn(execute(app, req, url, id, cancel));
        StatusCode::ACCEPTED.into_response()
    }

    async fn cache_key(app: &Arc<App>, req: &Submission, url: &str) -> Option<String> {
        // P0.5.4-A: do not read or write historical TXT entries for dialogues.
        // Nemotron model provenance is not yet part of the cache identity.
        if req.diarization.enabled() {
            return None;
        }
        app.cache.as_ref()?;
        let app = Arc::clone(app);
        let req = req.clone();
        let url = url.to_owned();
        tokio::task::spawn_blocking(move || {
            Cache::key(
                &app.cli,
                app.settings.config.as_deref(),
                Overrides {
                    model: app.settings.model.clone(),
                    yt_dlp_bin: app.settings.yt_dlp_bin.clone(),
                    ffmpeg_bin: app.settings.ffmpeg_bin.clone(),
                    whisper_bin: app.settings.whisper_bin.clone(),
                    ..Overrides::default()
                },
                &url,
                &req.language,
                req.mode.as_str(),
            )
            .ok()
        })
        .await
        .ok()
        .flatten()
    }

    fn finish(job: &mut Job, result: JobStatus) {
        job.status = if job.cancel.is_cancelled() {
            JobStatus::Cancelled
        } else {
            result
        };
        job.finished = Some(Instant::now());
    }

    fn cache_details(job: &mut Job, entry: &Entry) {
        job.cache_original_ms = Some(entry.original_ms);
        job.cache_created_unix = Some(entry.created_unix);
    }

    async fn execute(
        app: Arc<App>,
        req: Submission,
        url: String,
        id: u64,
        cancel: CancellationToken,
    ) {
        let key = cache_key(&app, &req, &url).await;
        let (lookup, cached) = match (&app.cache, &key, req.refresh) {
            (Some(_), Some(_), true) => ("bypass", None),
            (Some(cache), Some(key), false) => {
                let cache = cache.clone();
                let key = key.clone();
                match tokio::task::spawn_blocking(move || cache.load(&key)).await {
                    Ok(Ok(Some(entry))) => ("hit", Some(entry)),
                    Ok(Ok(None)) => ("miss", None),
                    _ => ("invalid", None),
                }
            }
            _ => ("unavailable", None),
        };
        {
            let mut job = app.status.lock().expect("job status");
            job.cache_state = lookup;
            if cancel.is_cancelled() {
                finish(&mut job, JobStatus::Cancelled);
                return;
            }
            if let Some(entry) = cached {
                cache_details(&mut job, &entry);
                job.stage = "cache";
                job.stage_started = job.started;
                finish(&mut job, JobStatus::Done { text: entry.text });
                return;
            }
        }
        let started = Instant::now();
        let result = run(&app, &req, &url, id, &cancel).await;
        let original_ms = millis(started.elapsed());
        // Check the effective configuration again before publishing a cache entry.
        let unchanged = if matches!(result, JobStatus::Done { .. }) && !cancel.is_cancelled() {
            if key.is_some() {
                cache_key(&app, &req, &url).await == key
            } else {
                false
            }
        } else {
            false
        };
        // Serialize final publication with cancellation. The slot stays occupied.
        let _ = tokio::task::spawn_blocking(move || {
            let mut job = app.status.lock().expect("job status");
            if !cancel.is_cancelled() {
                if let JobStatus::Done { ref text } = result {
                    job.cache_saved = Some(false);
                    if let (Some(cache), Some(key), true) = (&app.cache, &key, unchanged) {
                        if let Ok(entry) = cache.save(key, text, original_ms) {
                            cache_details(&mut job, &entry);
                            job.cache_saved = Some(true);
                        }
                    }
                }
            }
            finish(&mut job, result);
        })
        .await;
    }

    async fn status(State(app): State<Arc<App>>) -> Json<Snapshot> {
        Json(app.status.lock().expect("job status").snapshot())
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CancelRequest {
        job_id: u64,
    }

    async fn cancel_job(State(app): State<Arc<App>>, Json(req): Json<CancelRequest>) -> StatusCode {
        let job = app.status.lock().expect("job status");
        if job.id != req.job_id || !matches!(job.status, JobStatus::Running) {
            return StatusCode::CONFLICT;
        }
        job.cancel.cancel();
        StatusCode::ACCEPTED
    }

    // Drain both newline and carriage-return records, bounding memory even when
    // an external tool emits very long lines. Never store raw diagnostics.
    async fn drain_events(mut stderr: tokio::process::ChildStderr, app: &App, id: u64) {
        let mut chunk = [0; 4096];
        let mut line = Vec::with_capacity(512);
        let mut overflow = false;
        while let Ok(n) = stderr.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            for &byte in &chunk[..n] {
                if matches!(byte, b'\n' | b'\r') {
                    if !overflow {
                        if let Some(event) = parse_event(&line) {
                            let mut job = app.status.lock().expect("job status");
                            if job.id == id && matches!(job.status, JobStatus::Running) {
                                job.observe(event);
                            }
                        }
                    }
                    line.clear();
                    overflow = false;
                } else if line.len() < 512 {
                    line.push(byte);
                } else {
                    overflow = true;
                }
            }
        }
    }

    // The local operator controls CLI/config paths. The browser never supplies them.
    fn command(app: &App, req: &Submission, url: &str, output: &std::path::Path) -> Command {
        let mut cmd = Command::new(&app.cli);
        cmd.args(["transcribe", url, "--source", "yt-dlp", "--exporter", "txt"])
            .args([
                "--language",
                &req.language,
                "--transcript-source",
                if req.diarization.enabled() {
                    "whisper"
                } else {
                    req.mode.as_str()
                },
            ])
            .arg("--output")
            .arg(output);
        for (flag, path) in [
            ("--config", &app.settings.config),
            ("--yt-dlp-bin", &app.settings.yt_dlp_bin),
            ("--ffmpeg-bin", &app.settings.ffmpeg_bin),
            ("--whisper-bin", &app.settings.whisper_bin),
            ("--model", &app.settings.model),
        ] {
            if let Some(path) = path {
                cmd.arg(flag).arg(path);
            }
        }
        if req.diarization.enabled() {
            cmd.args(["--diarize", req.diarization.as_str()]);
            // Admission requires a server-side device. No browser-controlled argv.
            if let Some(device) = &app.settings.diarization_device {
                cmd.arg("--diarization-device").arg(device);
            }
            if let Some(path) = &app.settings.nemo_bin {
                cmd.arg("--nemo-bin").arg(path);
            }
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .env("GOTOO_VID2TXT_WEB_EVENTS", "1")
            .process_group(0);
        cmd
    }

    struct Group(Option<i32>);
    impl Group {
        fn stop(&mut self) {
            if let Some(pid) = self.0.take() {
                let _ = killpg(Pid::from_raw(pid), Signal::SIGKILL);
            }
        }
    }
    impl Drop for Group {
        fn drop(&mut self) {
            self.stop();
        }
    }

    fn failure(message: &'static str) -> JobStatus {
        JobStatus::Failed { message }
    }

    async fn run(
        app: &Arc<App>,
        req: &Submission,
        url: &str,
        id: u64,
        cancel: &CancellationToken,
    ) -> JobStatus {
        let mut builder = tempfile::Builder::new();
        builder
            .prefix("gotoo-vid2txt-web-")
            .permissions(std::fs::Permissions::from_mode(0o700));
        let Ok(dir) = builder.tempdir() else {
            return failure("Impossible de creer un espace temporaire prive.");
        };
        let output = dir.path().join(if req.diarization.enabled() {
            "dialogue.md"
        } else {
            "transcript.txt"
        });
        let mut cmd = tokio::process::Command::from(command(app, req, url, &output));
        cmd.kill_on_drop(true).env("TMPDIR", dir.path());
        let Ok(mut child) = cmd.spawn() else {
            return failure("Impossible de demarrer la CLI. Verifier son chemin.");
        };
        let mut group = Group(child.id().and_then(|id| i32::try_from(id).ok()));
        let stderr = child.stderr.take().expect("piped stderr");
        let reader_app = Arc::clone(app);
        let mut reader = tokio::spawn(async move {
            drain_events(stderr, &reader_app, id).await;
        });
        let outcome = tokio::select! {
            biased;
            _ = cancel.cancelled() => Some(JobStatus::Cancelled),
            result = tokio::time::timeout(TIMEOUT, child.wait()) => match result {
                Ok(Ok(s)) if s.success() => None,
                Ok(_) => Some(failure("La CLI a echoue. Verifier le modele, les outils et la video avec la CLI doctor.")),
                Err(_) => Some(failure("Delai maximal de 30 minutes depasse.")),
            },
        };
        group.stop();
        let _ = child.wait().await;
        if tokio::time::timeout(Duration::from_secs(1), &mut reader)
            .await
            .is_err()
        {
            reader.abort();
            let _ = reader.await;
        }
        if let Some(result) = outcome {
            return result;
        }
        let Ok(meta) = output.symlink_metadata() else {
            return failure("Transcription absente.");
        };
        if !meta.is_file() || meta.len() > MAX_TEXT {
            return failure("Transcription invalide ou trop volumineuse (4 Mio maximum).");
        }
        let mut text = String::new();
        if File::open(&output)
            .and_then(|f| f.take(MAX_TEXT + 1).read_to_string(&mut text))
            .is_err()
            || text.len() as u64 > MAX_TEXT
        {
            return failure("Impossible de lire la transcription.");
        }
        JobStatus::Done { text }
    }

    fn asset(content_type: &'static str, body: &'static str) -> (HeaderMap, &'static str) {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
        (headers, body)
    }

    pub async fn serve() -> gotoo_vid2txt::Result<()> {
        let settings = Settings::parse();
        if settings
            .diarization_device
            .as_deref()
            .is_some_and(|device| {
                device.trim().is_empty() || device.starts_with('-') || device.trim() != device
            })
        {
            return Err("invalid Web diarization device".into());
        }
        let cli = match &settings.cli_bin {
            Some(path) => path.canonicalize()?,
            None => std::env::current_exe()?.with_file_name("gotoo-vid2txt"),
        };
        if !cli.is_file() {
            return Err("CLI introuvable : compiler les deux binaires ou passer --cli-bin".into());
        }
        let mut idle = Job::new(0, "whisper");
        idle.status = JobStatus::Idle;
        idle.diarization_available = settings.diarization_device.is_some();
        idle.finished = Some(idle.started);
        let cache = settings
            .cache_dir
            .clone()
            .or_else(Cache::default_root)
            .and_then(|path| Cache::open(path).ok());
        if cache.is_none() {
            eprintln!("Cache Web indisponible : les transcriptions ne seront pas conservees.");
        }
        let state = Arc::new(App {
            settings,
            cli,
            status: Mutex::new(idle),
            cache,
        });
        let router = Router::new()
            .route(
                "/",
                get(|| async { Html(include_str!("../../web/index.html")) }),
            )
            .route(
                "/app.js",
                get(|| async {
                    asset(
                        "text/javascript; charset=utf-8",
                        include_str!("../../web/app.js"),
                    )
                }),
            )
            .route(
                "/style.css",
                get(|| async {
                    asset(
                        "text/css; charset=utf-8",
                        include_str!("../../web/style.css"),
                    )
                }),
            )
            .route("/api/status", get(status))
            .route("/api/transcribe", post(start))
            .route("/api/cancel", post(cancel_job))
            .layer(DefaultBodyLimit::max(4096))
            .layer(middleware::from_fn(local_only))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, PORT)).await?;
        println!("gotoo_vid2txt Web : http://127.0.0.1:{PORT}");
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn progress_events_are_bounded_and_monotonic() {
            assert_eq!(
                parse_event(b"whisper_print_progress_callback: progress =  37%"),
                Some(Event::Progress(37))
            );
            assert_eq!(
                parse_event(b"whisper_backend_init_gpu: using CUDA0 backend"),
                Some(Event::Cuda)
            );
            assert_eq!(
                parse_event(b"whisper_print_progress_callback: progress = 101%"),
                None
            );
            assert_eq!(parse_event(b"GOTOO_WEB_STAGE arbitrary"), None);
            assert_eq!(parse_event(b"secret URL or transcript"), None);
            let mut job = Job::new(1, "whisper");
            job.observe(Event::Progress(90));
            assert_eq!(job.percent, None);
            job.observe(Event::Stage("acquisition"));
            job.observe(Event::Stage("normalization"));
            job.observe(Event::Stage("whisper"));
            job.observe(Event::Progress(37));
            let activity = job.last_activity;
            job.observe(Event::Progress(10));
            job.observe(Event::Progress(37));
            assert_eq!(job.percent, Some(37));
            assert_eq!(job.last_activity, activity);
            job.observe(Event::Cuda);
            assert!(job.cuda);
            job.observe(Event::Stage("export"));
            assert_eq!(job.percent, None);
            assert_eq!(job.history.len(), 4);
        }

        #[test]
        fn diarization_stage_is_only_available_for_diarized_jobs() {
            assert_eq!(
                parse_event(b"GOTOO_WEB_STAGE diarization"),
                Some(Event::Stage("diarization"))
            );
            for mode in ["none", "simple", "adaptive"] {
                let mut job = Job::new(1, "whisper");
                job.diarization = mode;
                job.observe(Event::Stage("acquisition"));
                job.observe(Event::Stage("normalization"));
                job.observe(Event::Stage("whisper"));
                job.observe(Event::Progress(37));
                if mode != "none" {
                    job.observe(Event::Stage("export"));
                    assert_eq!(job.stage, "whisper");
                }
                job.observe(Event::Stage("diarization"));
                assert_eq!(
                    job.stage,
                    if mode == "none" {
                        "whisper"
                    } else {
                        "diarization"
                    }
                );
                if mode != "none" {
                    assert_eq!(job.percent, None);
                    job.observe(Event::Progress(99));
                    assert_eq!(job.percent, None);
                }
                job.observe(Event::Stage("export"));
                assert_eq!(job.stage, "export");
            }
        }

        #[test]
        fn facebook_reel_urls_are_exact_and_bounded() {
            for id in [
                "1",
                "0001",
                "2293031198220525",
                "12345678901234567890123456789012",
            ] {
                let raw = format!("https://www.facebook.com/reel/{id}");
                assert_eq!(canonical_url(&raw), Some(raw));
            }
        }

        #[test]
        fn facebook_rejects_unsupported_and_ambiguous_urls() {
            for raw in [
                "http://www.facebook.com/reel/123",
                "https://facebook.com/reel/123",
                "https://m.facebook.com/reel/123",
                "https://www.facebook.com./reel/123",
                "https://www.facebook.com.evil.test/reel/123",
                "https://www.facebоok.com/reel/123",
                "https://www.facebook.com@evil.test/reel/123",
                "https://user@www.facebook.com/reel/123",
                "https://@www.facebook.com/reel/123",
                "https://www.facebook.com:443/reel/123",
                "https://www.facebook.com:8080/reel/123",
                "https://www.facebook.com/reel/",
                "https://www.facebook.com/reel/123/",
                "https://www.facebook.com/reel/123/other",
                "https://www.facebook.com/reel/123?",
                "https://www.facebook.com/reel/123?tracking=discard",
                "https://www.facebook.com/reel/123#",
                "https://www.facebook.com/reel/123#fragment",
                "https://www.facebook.com/watch/123",
                "https://fb.watch/123",
                "https://www.instagram.com/reel/123",
                "https://www.facebook.com/reel/-123",
                "https://www.facebook.com/reel/1a3",
                "https://www.facebook.com/reel/１２３",
                "https://www.facebook.com/reel/123456789012345678901234567890123",
                "https://www.facebook.com/reel/%31%32%33",
                "https://www.facebook.com/reel/123%2F",
                "https://www.facebook.com/reel%2F123",
                "https://www.facebook.com/reel/123%5cother",
                "https://www.facebook.com/other/../reel/123",
                "https://www.facebook.com/%2e/reel/123",
                "https://www.facebook.com\\reel\\123",
                "https://www.facebook.com/reel/1\n23",
                " https://www.facebook.com/reel/123",
                "https://www.facebook.com/reel/123 ",
                "https://WWW.FACEBOOK.COM/reel/123",
                "https://www.%66acebook.com/reel/123",
                "https:///www.facebook.com/reel/123",
                "not a URL",
            ] {
                assert_eq!(canonical_url(raw), None, "{raw:?}");
            }
        }

        #[test]
        fn instagram_reels_urls_are_exact_and_bounded() {
            for id in ["DgKb8ORul0B", "DaxwLfnMZEU"] {
                let raw = format!("https://www.instagram.com/reels/{id}/");
                assert_eq!(canonical_url(&raw), Some(raw));
            }
        }

        #[test]
        fn instagram_rejects_unsupported_and_ambiguous_urls() {
            for raw in [
                "http://www.instagram.com/reels/DgKb8ORul0B/",
                "https://instagram.com/reels/DgKb8ORul0B/",
                "https://www.instagram.com.evil.test/reels/DgKb8ORul0B/",
                "https://user@www.instagram.com/reels/DgKb8ORul0B/",
                "https://www.instagram.com:443/reels/DgKb8ORul0B/",
                "https://www.instagram.com/reel/DgKb8ORul0B/",
                "https://www.instagram.com/p/DgKb8ORul0B/",
                "https://www.instagram.com/reels/DgKb8ORul0B",
                "https://www.instagram.com/reels/DgKb8ORul0B/?",
                "https://www.instagram.com/reels/DgKb8ORul0B/?igsh=x",
                "https://www.instagram.com/reels/DgKb8ORul0B/#",
                "https://www.instagram.com/reels/DgKb8ORul0B/extra",
                "https://www.instagram.com/reels/",
                "https://www.instagram.com/reels/DgKb8ORul0/",
                "https://www.instagram.com/reels/DgKb8ORul0BB/",
                "https://www.instagram.com/reels/%44gKb8ORul0B/",
                "https://www.instagram.com/other/../reels/DgKb8ORul0B/",
                " https://www.instagram.com/reels/DgKb8ORul0B/",
            ] {
                assert_eq!(canonical_url(raw), None, "{raw:?}");
            }
        }

        #[test]
        fn only_canonical_youtube_video_urls() {
            let expected = "https://www.youtube.com/watch?v=7Yx_7byZiFU";
            for raw in [
                expected,
                "https://youtu.be/7Yx_7byZiFU?si=ignored",
                "https://youtube.com/shorts/7Yx_7byZiFU",
            ] {
                assert_eq!(canonical_url(raw).as_deref(), Some(expected));
            }
            for raw in [
                "file:///etc/passwd",
                "https://127.0.0.1/",
                "https://youtube.com.evil.test/watch?v=7Yx_7byZiFU",
                "https://user@youtube.com/watch?v=7Yx_7byZiFU",
                "https://youtube.com:8080/watch?v=7Yx_7byZiFU",
                "https://youtube.com/watch?v=7Yx_7byZiFU&v=aaaaaaaaaaa",
                "https://youtu.be/7Yx_7byZiFU/other",
                "http://youtube.com/watch?v=7Yx_7byZiFU",
            ] {
                assert_eq!(canonical_url(raw), None, "{raw}");
            }
        }

        #[test]
        fn origin_must_match_local_host() {
            assert!(trusted_origin(
                "localhost:8780",
                Some("http://localhost:8780")
            ));
            assert!(!trusted_origin("localhost:8780", None));
            assert!(!trusted_origin("localhost:8780", Some("https://evil.test")));
            assert!(!trusted_origin(
                "evil.test:8780",
                Some("http://evil.test:8780")
            ));
            assert!(!trusted_origin(
                "localhost:8780",
                Some("http://127.0.0.1:8780")
            ));
        }

        #[test]
        fn rejects_unknown_request_fields_and_modes() {
            assert!(serde_json::from_str::<Submission>(
                r#"{"url":"x","language":"fr","mode":"bad"}"#
            )
            .is_err());
            assert!(serde_json::from_str::<Submission>(
                r#"{"url":"x","language":"fr","mode":"whisper","output":"/etc/passwd"}"#
            )
            .is_err());
            assert!(serde_json::from_str::<Submission>(
                r#"{"url":"x","language":"fr","mode":"whisper","diarization":"bad"}"#
            )
            .is_err());
            assert!(serde_json::from_str::<Submission>(
                r#"{"url":"x","language":"fr","mode":"whisper","diarization":"simple","diarization_device":"cpu"}"#
            ).is_err());
            assert!(!serde_json::from_str::<Submission>(
                r#"{"url":"x","language":"fr","mode":"whisper"}"#
            )
            .unwrap()
            .diarization
            .enabled());
            assert!(!valid_language("--help"));
        }
    }
}

#[cfg(target_os = "linux")]
#[tokio::main]
async fn main() {
    if let Err(error) = linux::serve().await {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("gotoo-vid2txt-web is currently supported only on Linux/WSL.");
    std::process::exit(1);
}
