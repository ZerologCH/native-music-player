//! Single-instance mutual exclusion via an exclusive PID lockfile.
//!
//! [`SingleInstanceGuard`] creates a lockfile atomically with
//! `OpenOptions::new().write(true).create_new(true)`, writes the current process
//! ID into it, detects and cleans up stale lockfiles from dead processes, and
//! removes the lockfile on [`Drop`].

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::PlatformError;

/// Default filename used by [`SingleInstanceGuard::acquire_default`].
pub const DEFAULT_LOCK_FILE_NAME: &str = "zerolog-native-music-player.lock";

/// Minimum age before an empty or unparseable lockfile is treated as stale,
/// preventing a race with a sibling process that just created the file and has
/// not finished flushing its PID yet.
const STALE_UNPARSEABLE_LOCK_AGE: Duration = Duration::from_secs(5);

/// Maximum number of atomic create attempts when recovering from a stale lock.
const MAX_ACQUIRE_ATTEMPTS: usize = 3;

/// Resolves the default directory for storing the single-instance lockfile.
///
/// On Unix, prefers `$XDG_RUNTIME_DIR` when set and pointing to an existing
/// directory, falling back to [`std::env::temp_dir`]. On non-Unix targets,
/// uses [`std::env::temp_dir`].
pub fn default_lock_dir() -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            if !runtime_dir.is_empty() {
                let candidate = PathBuf::from(runtime_dir);
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }

    std::env::temp_dir()
}

/// Exclusive single-instance guard backed by an OS lockfile containing the
/// owning process ID.
///
/// Dropping the guard removes the lockfile if it still records this guard's
/// PID, allowing subsequent instances to acquire the lock.
#[derive(Debug)]
pub struct SingleInstanceGuard {
    lock_path: PathBuf,
    pid: u32,
}

impl SingleInstanceGuard {
    /// Acquires the single-instance lock in [`default_lock_dir`] using
    /// [`DEFAULT_LOCK_FILE_NAME`].
    pub fn acquire_default() -> Result<Self, PlatformError> {
        Self::acquire_at(default_lock_dir().join(DEFAULT_LOCK_FILE_NAME))
    }

    /// Acquires a single-instance lock inside `dir` for the given `app_id`.
    ///
    /// `app_id` must be a non-empty filename token containing only ASCII
    /// alphanumeric characters, `-`, `_`, or `.` (and must not start with `.`
    /// or contain path traversal sequences).
    pub fn acquire_in_dir(dir: impl AsRef<Path>, app_id: &str) -> Result<Self, PlatformError> {
        validate_app_id(app_id)?;
        let file_name = if app_id.ends_with(".lock") {
            app_id.to_owned()
        } else {
            format!("{app_id}.lock")
        };
        let lock_path = dir.as_ref().join(file_name);
        Self::acquire_at(lock_path)
    }

    /// Acquires a single-instance lock at an explicit `lock_path`.
    pub fn acquire_at(lock_path: impl AsRef<Path>) -> Result<Self, PlatformError> {
        Self::acquire_at_with_liveness(lock_path.as_ref().to_path_buf(), is_process_alive)
    }

    /// Returns the filesystem path of the active lockfile.
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }

    /// Returns the process ID written into the lockfile.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    fn acquire_at_with_liveness<F>(lock_path: PathBuf, is_alive: F) -> Result<Self, PlatformError>
    where
        F: Fn(u32) -> bool,
    {
        if let Some(parent) = lock_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        let current_pid = std::process::id();

        for _ in 0..MAX_ACQUIRE_ATTEMPTS {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut file) => {
                    if let Err(err) = write_pid_file(&mut file, current_pid) {
                        let _ = fs::remove_file(&lock_path);
                        return Err(PlatformError::LockIo(err));
                    }
                    tracing::debug!(
                        path = %lock_path.display(),
                        pid = current_pid,
                        "acquired single-instance lock"
                    );
                    return Ok(Self {
                        lock_path,
                        pid: current_pid,
                    });
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    match read_lock_pid(&lock_path) {
                        Some(existing_pid) => {
                            if is_alive(existing_pid) {
                                return Err(PlatformError::AlreadyRunning {
                                    path: lock_path,
                                    pid: Some(existing_pid),
                                });
                            }

                            tracing::warn!(
                                path = %lock_path.display(),
                                stale_pid = existing_pid,
                                "removing stale single-instance lockfile for dead process"
                            );
                            remove_stale_lockfile(&lock_path)?;
                        }
                        None => {
                            if is_stale_unparseable_lock(&lock_path) {
                                tracing::warn!(
                                    path = %lock_path.display(),
                                    "removing stale unparseable single-instance lockfile"
                                );
                                remove_stale_lockfile(&lock_path)?;
                            } else {
                                return Err(PlatformError::AlreadyRunning {
                                    path: lock_path,
                                    pid: None,
                                });
                            }
                        }
                    }
                }
                Err(err) => return Err(PlatformError::LockIo(err)),
            }
        }

        Err(PlatformError::AlreadyRunning {
            pid: read_lock_pid(&lock_path),
            path: lock_path,
        })
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        match read_lock_pid(&self.lock_path) {
            Some(recorded_pid) if recorded_pid == self.pid => {
                if let Err(err) = fs::remove_file(&self.lock_path) {
                    if err.kind() != io::ErrorKind::NotFound {
                        tracing::warn!(
                            path = %self.lock_path.display(),
                            error = %err,
                            "failed to remove single-instance lockfile on drop"
                        );
                    }
                } else {
                    tracing::debug!(
                        path = %self.lock_path.display(),
                        pid = self.pid,
                        "released single-instance lock"
                    );
                }
            }
            Some(other_pid) => {
                tracing::warn!(
                    path = %self.lock_path.display(),
                    expected_pid = self.pid,
                    found_pid = other_pid,
                    "skipping lockfile removal on drop because owning PID changed"
                );
            }
            None => {}
        }
    }
}

fn validate_app_id(app_id: &str) -> Result<(), PlatformError> {
    if app_id.is_empty()
        || app_id.starts_with('.')
        || app_id.contains("..")
        || !app_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(PlatformError::LockIo(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid single-instance app_id `{app_id}`"),
        )));
    }
    Ok(())
}

fn write_pid_file(file: &mut File, pid: u32) -> io::Result<()> {
    writeln!(file, "{pid}")?;
    file.flush()?;
    file.sync_all()
}

fn read_lock_pid(path: &Path) -> Option<u32> {
    let contents = fs::read_to_string(path).ok()?;
    let trimmed = contents.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<u32>().ok()
}

fn remove_stale_lockfile(path: &Path) -> Result<(), PlatformError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(PlatformError::LockIo(err)),
    }
}

fn is_stale_unparseable_lock(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    let Ok(elapsed) = SystemTime::now().duration_since(modified) else {
        return false;
    };
    elapsed >= STALE_UNPARSEABLE_LOCK_AGE
}

/// Checks whether a process with the given `pid` currently appears to be alive.
///
/// Uses safe OS queries without unsafe code or shell interpolation. When
/// liveness cannot be determined conclusively, this errs on the side of
/// returning `true` so a live instance's lockfile is never clobbered.
fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }

    #[cfg(target_os = "linux")]
    {
        let proc_dir = PathBuf::from(format!("/proc/{pid}"));
        if !proc_dir.exists() {
            return false;
        }
        if let Ok(status) = fs::read_to_string(proc_dir.join("status")) {
            for line in status.lines() {
                if let Some(state) = line.strip_prefix("State:") {
                    // Treat zombie processes ('Z') as no longer alive.
                    if state.trim_start().starts_with('Z') {
                        return false;
                    }
                    break;
                }
            }
        }
        true
    }

    #[cfg(all(unix, not(target_os = "linux")))]
    {
        use std::process::{Command, Stdio};

        match Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
        {
            Ok(output) => {
                if output.status.success() {
                    return true;
                }
                let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
                // EPERM means the process exists under another user.
                stderr.contains("operation not permitted") || stderr.contains("not permitted")
            }
            Err(_) => true,
        }
    }

    #[cfg(target_os = "windows")]
    {
        use std::process::{Command, Stdio};

        let filter = format!("PID eq {pid}");
        match Command::new("tasklist")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
        {
            Ok(output) if output.status.success() => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                stdout.contains(&format!(",\"{pid}\","))
            }
            _ => true,
        }
    }

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn single_instance_enforces_mutual_exclusion_and_releases_on_drop() {
        let dir = tempdir().expect("create tempdir");

        let guard1 = SingleInstanceGuard::acquire_in_dir(dir.path(), "nmp-test-instance")
            .expect("first acquire should succeed");
        let lock_path = guard1.lock_path().to_path_buf();
        assert!(lock_path.exists());
        assert_eq!(guard1.pid(), std::process::id());
        assert_eq!(read_lock_pid(&lock_path), Some(std::process::id()));

        let err = SingleInstanceGuard::acquire_in_dir(dir.path(), "nmp-test-instance")
            .expect_err("second concurrent acquire must fail");
        match err {
            PlatformError::AlreadyRunning { path, pid } => {
                assert_eq!(path, lock_path);
                assert_eq!(pid, Some(std::process::id()));
            }
            other => panic!("expected AlreadyRunning, got {other:?}"),
        }

        drop(guard1);
        assert!(
            !lock_path.exists(),
            "lockfile must be cleaned up when guard is dropped"
        );

        let guard2 = SingleInstanceGuard::acquire_in_dir(dir.path(), "nmp-test-instance")
            .expect("re-acquire after drop should succeed");
        assert!(guard2.lock_path().exists());
        drop(guard2);
        assert!(!lock_path.exists());
    }

    #[test]
    fn stale_pid_lockfile_is_detected_and_replaced() {
        let dir = tempdir().expect("create tempdir");
        let lock_path = dir.path().join("stale-test.lock");

        // Write a PID that cannot exist (exceeds Linux PID_MAX_LIMIT 4_194_304).
        let stale_pid: u32 = 999_999_999;
        fs::write(&lock_path, format!("{stale_pid}\n")).expect("write stale lockfile");

        let guard = SingleInstanceGuard::acquire_at_with_liveness(lock_path.clone(), |pid| {
            pid != stale_pid
        })
        .expect("stale lockfile should be cleaned up and re-acquired");

        assert_eq!(guard.pid(), std::process::id());
        assert_eq!(read_lock_pid(&lock_path), Some(std::process::id()));

        drop(guard);
        assert!(!lock_path.exists());
    }

    #[test]
    fn stale_pid_detection_works_with_real_os_liveness_check() {
        let dir = tempdir().expect("create tempdir");
        let lock_path = dir.path().join("real-stale-test.lock");

        // PID 0 is never a live user-space instance on any OS.
        fs::write(&lock_path, "0\n").expect("write dead pid lockfile");

        let guard = SingleInstanceGuard::acquire_at(&lock_path)
            .expect("lockfile with PID 0 should be detected as stale");
        assert_eq!(read_lock_pid(&lock_path), Some(std::process::id()));
        drop(guard);
        assert!(!lock_path.exists());
    }

    #[test]
    fn invalid_app_id_is_rejected() {
        let dir = tempdir().expect("create tempdir");
        for bad in ["", "../escape", "sub/dir", ".hidden", "bad name"] {
            let err = SingleInstanceGuard::acquire_in_dir(dir.path(), bad)
                .expect_err("invalid app_id should be rejected");
            assert!(matches!(err, PlatformError::LockIo(_)));
        }
    }
}
