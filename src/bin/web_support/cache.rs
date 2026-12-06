//! Private, best-effort persistent cache for the local Web frontend.
use gotoo_vid2txt::config::{AudioBackend, Config, ExportBackend, Overrides, SourceBackend};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{DirBuilder, File},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_RECORD: u64 = 26 * 1024 * 1024;
const MAX_TEXT: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(super) struct Cache {
    root: PathBuf,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub key: String,
    pub text: String,
    pub original_ms: u64,
    pub created_unix: u64,
}

fn invalid(message: &str) -> io::Error {
    io::Error::other(message)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(result, "{byte:02x}").expect("write to string");
    }
    result
}

fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(invalid("not a regular file"));
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    let after = file.metadata()?;
    if before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(invalid("file changed while fingerprinting"));
    }
    Ok(hex(&hash.finalize()))
}

fn executable(path: &Path) -> io::Result<PathBuf> {
    if path.components().count() > 1 || path.is_absolute() {
        return path.canonicalize();
    }
    let env = std::env::var_os("PATH").ok_or_else(|| invalid("PATH absent"))?;
    std::env::split_paths(&env)
        .map(|dir| dir.join(path))
        .find(|candidate| {
            candidate
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
        .ok_or_else(|| invalid("executable unavailable"))?
        .canonicalize()
}

impl Cache {
    pub(super) fn open(root: PathBuf) -> io::Result<Self> {
        if !root.exists() {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&root)?;
        }
        let meta = root.symlink_metadata()?;
        if !meta.is_dir() || meta.permissions().mode() & 0o777 != 0o700 {
            return Err(invalid(
                "cache directory must be private (0700), not a symlink",
            ));
        }
        Ok(Self {
            root: root.canonicalize()?,
        })
    }

    pub(super) fn default_root() -> Option<PathBuf> {
        let root = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".cache")))?;
        Some(root.join("gotoo-vid2txt").join("web-v1"))
    }

    pub(super) fn key(
        cli: &Path,
        config_path: Option<&Path>,
        overrides: Overrides,
        url: &str,
        language: &str,
        mode: &str,
    ) -> gotoo_vid2txt::Result<String> {
        let mut config = Config::load(config_path)?;
        config.apply(overrides);
        config.profile.default.source = SourceBackend::YtDlp;
        config.profile.default.exporter = ExportBackend::Txt;
        let yt = hash_file(&executable(&config.backends.yt_dlp.binary)?)?;
        let (ffmpeg, whisper, model) = if mode == "youtube" {
            (None, None, None)
        } else {
            let ffmpeg = if config.profile.default.audio == AudioBackend::Ffmpeg {
                Some(hash_file(&executable(&config.backends.ffmpeg.binary)?)?)
            } else {
                None
            };
            let whisper = hash_file(&executable(
                config
                    .backends
                    .whisper_cpp
                    .binary
                    .as_deref()
                    .unwrap_or_else(|| Path::new("whisper-cli")),
            )?)?;
            let model = config
                .backends
                .whisper_cpp
                .model
                .as_deref()
                .ok_or("model absent")?;
            (ffmpeg, Some(whisper), Some(hash_file(model)?))
        };
        let identity = serde_json::json!({
            "version": 1,
            "url": url,
            "language": language,
            "mode": mode,
            "config": config,
            "cli": hash_file(cli)?,
            "yt_dlp": yt,
            "ffmpeg": ffmpeg,
            "whisper": whisper,
            "model": model,
        });
        Ok(hex(&Sha256::digest(serde_json::to_vec(&identity)?)))
    }

    fn path(&self, key: &str) -> PathBuf {
        debug_assert!(key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()));
        self.root.join(format!("{key}.json"))
    }

    pub(super) fn load(&self, key: &str) -> io::Result<Option<Entry>> {
        let path = self.path(key);
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 || meta.len() > MAX_RECORD {
            return Err(invalid("invalid cache entry"));
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_RECORD + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_RECORD {
            return Err(invalid("oversized cache entry"));
        }
        let entry: Entry = serde_json::from_slice(&bytes)?;
        if entry.key != key || entry.text.len() > MAX_TEXT {
            return Err(invalid("cache entry mismatch"));
        }
        Ok(Some(entry))
    }

    pub(super) fn save(&self, key: &str, text: &str, original_ms: u64) -> io::Result<Entry> {
        let entry = Entry {
            key: key.to_owned(),
            text: text.to_owned(),
            original_ms,
            created_unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_secs(),
        };
        let mut file = tempfile::NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer(&mut file, &entry)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(self.path(key)).map_err(|error| error.error)?;
        // Persist the directory entry as well as file contents.
        File::open(&self.root)?.sync_all()?;
        Ok(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_key(url: &str, language: &str, mode: &str) -> String {
        // Fixed relative config paths and bytes make this fixture independent of
        // checkout location. These files are fingerprinted, never executed.
        let file = PathBuf::from("tests/fixtures/web/cache-key-v1.bin");
        Cache::key(
            &file,
            None,
            Overrides {
                yt_dlp_bin: Some(file.clone()),
                ffmpeg_bin: Some(file.clone()),
                whisper_bin: Some(file.clone()),
                model: Some(file.clone()),
                ..Overrides::default()
            },
            url,
            language,
            mode,
        )
        .unwrap()
    }

    #[test]
    fn historical_youtube_v1_key_is_preserved() {
        assert_eq!(
            fixture_key(
                "https://www.youtube.com/watch?v=7Yx_7byZiFU",
                "fr",
                "whisper"
            ),
            "8ebecb07a36b6c4cbd269e71bfe9117543b555ab8d5c648a82bb2a69d37822d5"
        );
    }

    #[test]
    fn platform_id_language_and_method_separate_keys() {
        let facebook = "https://www.facebook.com/reel/2293031198220525";
        let base = fixture_key(facebook, "fr", "whisper");
        for (url, language, mode) in [
            (
                "https://www.facebook.com/reel/2293031198220526",
                "fr",
                "whisper",
            ),
            ("https://www.facebook.com/reel/0001", "fr", "whisper"),
            (
                "https://www.youtube.com/watch?v=22930311982",
                "fr",
                "whisper",
            ),
            (facebook, "en", "whisper"),
            (facebook, "fr", "auto"),
        ] {
            assert_ne!(base, fixture_key(url, language, mode));
        }
    }
}
