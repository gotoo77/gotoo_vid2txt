//! Versioned agent-facing data. Transcript text is always untrusted data.
use crate::domain::Segment;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_DURATION_SECONDS: u64 = 7200;
pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_RESULT_BYTES: usize = 512 * 1024;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VideoInfoRequest {
    /// Public HTTPS YouTube watch, shorts or youtu.be URL. No tracking parameters.
    pub url: String,
}

#[derive(Debug, Default, Clone, Copy, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Auto,
    Captions,
    Audio,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TranscribeRequest {
    pub url: String,
    /// Caption language code, e.g. fr or fr-FR; omitted/auto uses original language.
    pub language: Option<String>,
    #[serde(default)]
    pub mode: Mode,
    /// Absolute video seconds, inclusive; result filtering, not partial inference.
    #[schemars(range(min = 0, max = 7200))]
    pub start_seconds: Option<f64>,
    /// Absolute video seconds, exclusive. Segments overlapping boundaries stay whole.
    #[schemars(range(min = 0, max = 7200))]
    pub end_seconds: Option<f64>,
}

#[derive(Debug)]
pub struct Validated {
    pub url: String,
    pub id: String,
    pub language: String,
    pub mode: Mode,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CaptionKind {
    Manual,
    Automatic,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Caption {
    pub language: String,
    pub kind: CaptionKind,
    pub json3_available: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct VideoInfo {
    pub schema_version: u32,
    pub video_id: String,
    pub title: String,
    pub duration_seconds: f64,
    pub original_language: Option<String>,
    pub captions: Vec<Caption>,
    pub untrusted_data: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Interval {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Provenance {
    pub backend: String,
    pub caption_track: Option<String>,
    /// Null when the extractor does not provide a caption URL to inspect.
    pub translated: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Transcription {
    pub schema_version: u32,
    pub video_id: String,
    pub language: String,
    pub segments: Vec<Segment>,
    pub provenance: Provenance,
    pub warnings: Vec<String>,
    pub selection: Interval,
    /// Extent of the full source processed; not a claim of continuous speech.
    pub processed: Interval,
    /// Extent of the returned complete segments; null if none overlap.
    pub covered: Option<Interval>,
    pub partial_inference: bool,
    pub untrusted_data: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct McpFailure(pub &'static str);
pub type Result<T> = std::result::Result<T, McpFailure>;

impl McpFailure {
    pub fn invalid() -> Self {
        Self("invalid_arguments")
    }
    pub fn output() -> Self {
        Self("invalid_output")
    }
    pub fn limit() -> Self {
        Self("limit_exceeded")
    }
}

pub fn youtube_url(input: &str) -> Result<(String, String)> {
    if input.len() > 256 || input.bytes().any(|b| b.is_ascii_whitespace() || b == b'\\') {
        return Err(McpFailure::invalid());
    }
    let rest = input
        .strip_prefix("https://")
        .ok_or_else(McpFailure::invalid)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if !matches!(
        authority,
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "youtu.be"
    ) {
        return Err(McpFailure::invalid());
    }
    let url = url::Url::parse(input).map_err(|_| McpFailure::invalid())?;
    if url.fragment().is_some() {
        return Err(McpFailure::invalid());
    }
    let id = if authority == "youtu.be" && url.query().is_none() {
        url.path()
            .strip_prefix('/')
            .ok_or_else(McpFailure::invalid)?
            .to_owned()
    } else if url.path() == "/watch" {
        let pairs = url.query_pairs().collect::<Vec<_>>();
        if pairs.len() != 1 || pairs[0].0 != "v" {
            return Err(McpFailure::invalid());
        }
        pairs[0].1.to_string()
    } else if url.query().is_none() {
        url.path()
            .strip_prefix("/shorts/")
            .ok_or_else(McpFailure::invalid)?
            .to_owned()
    } else {
        return Err(McpFailure::invalid());
    };
    if id.len() != 11
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err(McpFailure::invalid());
    }
    Ok((format!("https://www.youtube.com/watch?v={id}"), id))
}

pub fn valid_language(code: &str) -> bool {
    if code == "auto" {
        return true;
    }
    if code.len() > 35 {
        return false;
    }
    let mut parts = code.split('-');
    let first = parts.next().unwrap_or("");
    (2..=3).contains(&first.len())
        && first.bytes().all(|c| c.is_ascii_alphabetic())
        && parts
            .all(|p| !p.is_empty() && p.len() <= 8 && p.bytes().all(|c| c.is_ascii_alphanumeric()))
}

impl TranscribeRequest {
    pub fn validate(self) -> Result<Validated> {
        let (url, id) = youtube_url(&self.url)?;
        let language = self.language.unwrap_or_else(|| "auto".into());
        let start = self.start_seconds.unwrap_or(0.0);
        let end = self.end_seconds;
        if !valid_language(&language)
            || !valid_seconds(start)
            || end.is_some_and(|v| !valid_seconds(v) || v <= start)
        {
            return Err(McpFailure::invalid());
        }
        let start_ms = (start * 1000.0).round() as u64;
        let end_ms = end.map(|v| (v * 1000.0).round() as u64);
        if end_ms.is_some_and(|v| v <= start_ms) {
            return Err(McpFailure::invalid());
        }
        Ok(Validated {
            url,
            id,
            language,
            mode: self.mode,
            start_ms,
            end_ms,
        })
    }
}
fn valid_seconds(value: f64) -> bool {
    value.is_finite() && (0.0..=MAX_DURATION_SECONDS as f64).contains(&value)
}
