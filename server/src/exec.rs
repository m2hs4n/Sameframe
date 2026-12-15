//! Running external tools (ffmpeg, ffprobe, yt-dlp) safely: argument vectors (never a
//! shell), no stdin, their own process group, a timeout, and cancellation that kills the
//! whole group (yt-dlp spawns ffmpeg children of its own).

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub enum ExecError {
    /// The binary does not exist.
    NotFound,
    Timeout,
    Cancelled,
    Io(io::Error),
}

impl std::fmt::Display for ExecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("program not found"),
            Self::Timeout => f.write_str("timed out"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for ExecError {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::NotFound {
            Self::NotFound
        } else {
            Self::Io(e)
        }
    }
}

pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    /// The last non-empty stderr lines, for logs and error messages.
    pub fn stderr_tail(&self) -> String {
        let text = String::from_utf8_lossy(&self.stderr);
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        lines[lines.len().saturating_sub(3)..].join(" | ")
    }
}

/// A command with the common settings: no stdin, own process group, killed when dropped.
pub fn command(bin: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(bin);
    cmd.stdin(Stdio::null()).kill_on_drop(true).process_group(0);
    cmd
}

/// Kills a child's whole process group when dropped (unless disarmed after a clean exit).
pub struct GroupGuard(Option<u32>);

impl GroupGuard {
    pub fn new(child: &Child) -> Self {
        Self(child.id())
    }
    pub fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for GroupGuard {
    fn drop(&mut self) {
        if let Some(pid) = self.0.take() {
            // SAFETY: plain syscall; a negative pid addresses the process group we created
            // with `process_group(0)` (its id equals the leader's pid).
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
        }
    }
}

/// Runs `cmd` to completion and collects its output, bounded by `timeout` and `cancel`.
pub async fn run(
    mut cmd: Command,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<Output, ExecError> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = cmd.spawn()?;
    let mut guard = GroupGuard::new(&child);
    let out = tokio::select! {
        r = child.wait_with_output() => r?,
        () = tokio::time::sleep(timeout) => return Err(ExecError::Timeout),
        () = cancel.cancelled() => return Err(ExecError::Cancelled),
    };
    guard.disarm();
    Ok(Output {
        status: out.status,
        stdout: out.stdout,
        stderr: out.stderr,
    })
}

/// Resolves `bin` like a shell would (a path, or a name on `PATH`) without running it.
pub fn find_executable(bin: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let is_exec = |p: &Path| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if bin.contains('/') {
        let p = PathBuf::from(bin);
        return is_exec(&p).then_some(p);
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(bin))
            .find(|p| is_exec(p))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn runs_times_out_and_cancels() {
        let never = CancellationToken::new();
        let mut cmd = command("sh");
        cmd.args(["-c", "echo out; echo err >&2; exit 3"]);
        let out = run(cmd, Duration::from_secs(5), &never).await.unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(out.stdout, b"out\n");
        assert_eq!(out.stderr_tail(), "err");

        let mut cmd = command("sleep");
        cmd.arg("10");
        assert!(matches!(
            run(cmd, Duration::from_millis(50), &never).await,
            Err(ExecError::Timeout)
        ));

        let cancel = CancellationToken::new();
        cancel.cancel();
        let mut cmd = command("sleep");
        cmd.arg("10");
        assert!(matches!(
            run(cmd, Duration::from_secs(5), &cancel).await,
            Err(ExecError::Cancelled)
        ));

        let cmd = command("definitely-not-a-real-binary-xyz");
        assert!(matches!(
            run(cmd, Duration::from_secs(1), &never).await,
            Err(ExecError::NotFound)
        ));
    }

    #[test]
    fn finds_executables() {
        assert!(find_executable("sh").is_some());
        assert!(find_executable("/bin/sh").is_some());
        assert!(find_executable("definitely-not-a-real-binary-xyz").is_none());
        assert!(find_executable("/etc/hostname-not-exec").is_none());
    }
}
