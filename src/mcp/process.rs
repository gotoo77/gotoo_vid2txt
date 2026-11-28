//! Supervision for the MCP boundary; the existing synchronous CLI stays unchanged.
use super::contract::{McpFailure, Result, MAX_JSON_BYTES};
use nix::{
    sys::{
        resource::{setrlimit, Resource},
        signal::{killpg, Signal},
    },
    unistd::Pid,
};
use std::{
    io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_WORKSPACE_BYTES: u64 = 512 * 1024 * 1024;

pub struct Execution {
    pub scratch: tempfile::TempDir,
    pub deadline: Instant,
    pub ct: CancellationToken,
}

impl Execution {
    pub fn new(root: Option<&Path>, seconds: u64, ct: CancellationToken) -> Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        let mut b = tempfile::Builder::new();
        b.prefix("vid2txt-mcp-")
            .permissions(std::fs::Permissions::from_mode(0o700));
        let scratch = match root {
            Some(p) => b.tempdir_in(p),
            None => b.tempdir(),
        }
        .map_err(|_| McpFailure("workspace_unavailable"))?;
        Ok(Self {
            scratch,
            deadline: Instant::now() + Duration::from_secs(seconds),
            ct,
        })
    }

    pub async fn run(&self, mut cmd: Command) -> Result<Vec<u8>> {
        if self.ct.is_cancelled() {
            return Err(McpFailure("cancelled"));
        }
        cmd.current_dir(self.scratch.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Programs are operator-selected and trusted. No credentials, proxies or
        // user configuration are inherited by tools. Resolve programs before this.
        cmd.env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", self.scratch.path())
            .env("TMPDIR", self.scratch.path())
            .env("XDG_CACHE_HOME", self.scratch.path())
            .env("LANG", "C.UTF-8");
        cmd.process_group(0);
        // SAFETY: the post-fork closure performs only the setrlimit syscall and
        // converts its numeric errno; no allocation, locks or other Rust runtime.
        unsafe {
            cmd.pre_exec(|| {
                setrlimit(Resource::RLIMIT_FSIZE, MAX_FILE_BYTES, MAX_FILE_BYTES)
                    .map_err(|e| io::Error::from_raw_os_error(e as i32))
            });
        }
        let mut cmd = tokio::process::Command::from(cmd);
        cmd.kill_on_drop(true);
        let mut child = cmd
            .spawn()
            .map_err(|_| McpFailure("dependency_unavailable"))?;
        let group = Group(child.id().ok_or(McpFailure("dependency_failed"))? as i32);
        let stdout = child.stdout.take().ok_or(McpFailure("dependency_failed"))?;
        let stderr = child.stderr.take().ok_or(McpFailure("dependency_failed"))?;
        let outcome = tokio::select! {
            biased;
            _ = self.ct.cancelled() => Err(McpFailure("cancelled")),
            _ = tokio::time::sleep_until(self.deadline) => Err(McpFailure("timeout")),
            error = monitor(self.scratch.path()) => Err(error),
            result = async {
                let (bytes, diagnostics, status) = tokio::try_join!(read_limited(stdout,MAX_JSON_BYTES), read_limited(stderr,64*1024), async {
                    let status = child.wait().await.map_err(|_| McpFailure("dependency_failed"))?;
                    // A successful leader may have left children holding its pipes.
                    group.stop();
                    Ok::<_,McpFailure>(status)
                })?;
                if incomplete_caption_catalog(&diagnostics) {
                    return Err(McpFailure("provider_restricted"));
                }
                if !status.success() {
                    use std::os::unix::process::ExitStatusExt;
                    return Err(if status.signal() == Some(nix::libc::SIGXFSZ) {
                        McpFailure::limit()
                    } else { classify_failure(&diagnostics) });
                }
                check_workspace(self.scratch.path())?;
                Ok(bytes)
            } => result,
        };
        // Always stop descendants, await the leader, then allow scratch cleanup.
        group.stop();
        let _ = child.wait().await;
        outcome
    }

    pub async fn file(&self, name: &str) -> Result<Vec<u8>> {
        let path = self.scratch.path().join(name);
        let metadata = tokio::fs::symlink_metadata(&path)
            .await
            .map_err(|_| McpFailure::output())?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(McpFailure::output());
        }
        if metadata.len() > MAX_JSON_BYTES as u64 {
            return Err(McpFailure::limit());
        }
        let f = tokio::fs::File::open(path)
            .await
            .map_err(|_| McpFailure::output())?;
        read_limited(f, MAX_JSON_BYTES).await
    }
}

fn classify_failure(diagnostics: &[u8]) -> McpFailure {
    // Classification only: never return or log the raw diagnostic (signed URLs,
    // file paths and credentials can appear even on errors).
    let contains = |needle: &[u8]| diagnostics.windows(needle.len()).any(|w| w == needle);
    if contains(b"ModuleNotFoundError") {
        McpFailure("dependency_unavailable")
    } else if contains(b"HTTP Error 429") {
        McpFailure("provider_rate_limited")
    } else if contains(b"HTTP Error 403") || contains(b"Sign in") {
        McpFailure("provider_restricted")
    } else {
        McpFailure("dependency_failed")
    }
}

fn incomplete_caption_catalog(diagnostics: &[u8]) -> bool {
    [
        b"subtitles require a PO Token".as_slice(),
        b"missing subtitles languages because a PO token".as_slice(),
    ]
    .iter()
    .any(|needle| diagnostics.windows(needle.len()).any(|s| s == *needle))
}

struct Group(i32);
impl Group {
    fn stop(&self) {
        let _ = killpg(Pid::from_raw(self.0), Signal::SIGKILL);
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn read_limited(mut input: impl AsyncRead + Unpin, max: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let n = input
            .read(&mut chunk)
            .await
            .map_err(|_| McpFailure("dependency_failed"))?;
        if n == 0 {
            return Ok(bytes);
        }
        if bytes.len() + n > max {
            return Err(McpFailure::limit());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
}

fn check_workspace(root: &Path) -> Result<()> {
    let mut pending = vec![PathBuf::from(root)];
    let mut count = 0;
    let mut size = 0u64;
    while let Some(dir) = pending.pop() {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err(McpFailure::output()),
        };
        for entry in entries {
            let entry = entry.map_err(|_| McpFailure::output())?;
            count += 1;
            if count > 128 {
                return Err(McpFailure::limit());
            }
            let Some(m) = scan_entry(&entry.path())? else {
                continue;
            };
            if m.file_type().is_symlink() {
                return Err(McpFailure::output());
            }
            if m.is_dir() {
                pending.push(entry.path());
            } else if m.is_file() {
                size = size.saturating_add(m.len());
                if m.len() > MAX_FILE_BYTES || size > MAX_WORKSPACE_BYTES {
                    return Err(McpFailure::limit());
                }
            } else {
                return Err(McpFailure::output());
            }
        }
    }
    Ok(())
}

fn scan_entry(path: &Path) -> Result<Option<std::fs::Metadata>> {
    match path.symlink_metadata() {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(McpFailure::output()),
    }
}

async fn monitor(root: &Path) -> McpFailure {
    loop {
        if let Err(e) = check_workspace(root) {
            return e;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Add policy arguments before the existing `--` terminator, preserving argv.
pub fn policy_command(original: Command, extra: &[&str], format: Option<&str>) -> Command {
    let mut result = Command::new(original.get_program());
    let mut replace_format = false;
    for arg in original.get_args() {
        if arg == "--" {
            result.args(extra);
        }
        if replace_format {
            result.arg(format.unwrap_or_else(|| arg.to_str().unwrap_or("")));
            replace_format = false;
        } else {
            result.arg(arg);
            replace_format = arg == "--format" && format.is_some();
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renamed_part_file_is_not_a_quota_scan_failure() {
        let root = tempfile::tempdir().unwrap();
        let part = root.path().join("source.part");
        std::fs::write(&part, b"media").unwrap();
        let listed = std::fs::read_dir(root.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        std::fs::rename(part, root.path().join("source.m4a")).unwrap();
        assert!(scan_entry(&listed).unwrap().is_none());
        check_workspace(root.path()).unwrap();
    }
}
