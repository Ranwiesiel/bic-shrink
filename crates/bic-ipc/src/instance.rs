//! Cross-process single-instance guard.
//!
//! Two compressions must never run at once: they would race into the same
//! output paths. [`InstanceGuard`] holds an advisory OS lock on a lock file for
//! as long as it is alive, so a second process either waits or gives up with
//! [`AcquireError::Busy`].
//!
//! The lock file itself is never deleted: unlinking it while another process
//! holds (or is about to acquire) the same path would let both succeed.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Exit condition when a held lock is not released in time.
#[derive(Debug)]
pub enum AcquireError {
    /// Another process (or guard) holds the lock and the deadline expired.
    Busy,
    /// The lock file could not be opened or locked.
    Io(io::Error),
}

impl std::fmt::Display for AcquireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => write!(f, "another instance is already running"),
            Self::Io(err) => write!(f, "lock failed: {err}"),
        }
    }
}

impl std::error::Error for AcquireError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Busy => None,
            Self::Io(err) => Some(err),
        }
    }
}

impl From<io::Error> for AcquireError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// How often a waiting acquisition retries the lock.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Default wait before [`InstanceGuard::acquire`] reports
/// [`AcquireError::Busy`], overridable with `BIC_LOCK_TIMEOUT_MS`.
const DEFAULT_TIMEOUT_MS: u64 = 120_000;

/// Holds an exclusive cross-process lock for as long as it is alive.
///
/// The lock is released on drop; the lock file stays on disk.
#[derive(Debug)]
pub struct InstanceGuard {
    file: File,
}

impl InstanceGuard {
    /// Acquires the default lock path, waiting up to `BIC_LOCK_TIMEOUT_MS`
    /// (default 120 s).
    pub fn acquire() -> Result<Self, AcquireError> {
        Self::acquire_at(default_lock_path(), default_timeout())
    }

    /// Acquires `path`, polling every 50 ms until `timeout` elapses.
    ///
    /// The timeout is measured from this call. Returns
    /// [`AcquireError::Busy`] if the lock is still held when it expires.
    pub fn acquire_at(path: PathBuf, timeout: Duration) -> Result<Self, AcquireError> {
        // Elapsed time, not a `Instant + Duration` deadline: the addition
        // panics on overflow for a caller-supplied `Duration::MAX`.
        let started = Instant::now();
        loop {
            if let Some(guard) = Self::try_acquire_at(path.clone())? {
                return Ok(guard);
            }
            let elapsed = started.elapsed();
            if elapsed >= timeout {
                return Err(AcquireError::Busy);
            }
            std::thread::sleep(POLL_INTERVAL.min(timeout - elapsed));
        }
    }

    /// Takes a single non-blocking attempt at `path`.
    ///
    /// `Ok(None)` means the lock is held elsewhere; it is not an error.
    pub fn try_acquire_at(path: PathBuf) -> io::Result<Option<Self>> {
        let file = open_lock_file(&path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(err)) => Err(err),
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // Nothing useful to do if unlocking fails: the handle is closing and
        // the OS releases the lock with it. Deliberately not `unwrap()`.
        let _ = self.file.unlock();
    }
}

/// Path of the process-wide lock file.
///
/// `BIC_LOCK_PATH` wins when set; otherwise a per-platform default under the
/// temp (or runtime) directory.
pub fn default_lock_path() -> PathBuf {
    if let Some(path) = std::env::var_os("BIC_LOCK_PATH") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    platform_lock_path()
}

fn open_lock_file(path: &Path) -> io::Result<File> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)
}

fn default_timeout() -> Duration {
    let millis = std::env::var("BIC_LOCK_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_TIMEOUT_MS);
    Duration::from_millis(millis)
}

#[cfg(windows)]
fn platform_lock_path() -> PathBuf {
    std::env::temp_dir().join("bic-instance.lock")
}

#[cfg(unix)]
fn platform_lock_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("bic.lock");
        }
    }
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| String::from("unknown"));
    std::env::temp_dir().join(format!("bic-{user}.lock"))
}

#[cfg(not(any(windows, unix)))]
fn platform_lock_path() -> PathBuf {
    std::env::temp_dir().join("bic-instance.lock")
}
