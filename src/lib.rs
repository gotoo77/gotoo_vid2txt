//! Extensible video-to-transcript pipeline.
//!
//! - Acquisition, decoding, transcription and publication are independently testable.
//! - The public domain model deliberately does not depend on a speech-engine SDK.
//! - This release is an **unvalidated alpha candidate**, not yet a stable API.

pub mod acquisition;
pub mod audio;
pub mod config;
pub mod diarization;
pub mod domain;
pub mod export;
pub mod output;
pub mod pipeline;
pub mod registry;
pub mod transcription;
pub mod youtube_captions;

#[cfg(target_os = "linux")]
pub mod mcp;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
