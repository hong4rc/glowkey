//! One GlowKey at a time, across both app identities.
//!
//! Two running at once means two event taps on one keyboard: each keeps its own
//! engine session and each emits, so every Vietnamese edit lands twice. `GlowKey`
//! and `GlowKey Dev` are separate apps to macOS, and Launch Services only keeps a
//! second copy of the *same* bundle from starting, so nothing stopped the two
//! identities, or two copies of one bundle at different paths, from running
//! together. The wrapper scripts stop both before launching, but the login item,
//! Finder and Spotlight do not go through them.
//!
//! The log of 2026-12-04 shows the gap: two `STARTUP waiting for the
//! Accessibility permission` lines with no exit between them, two processes at
//! the gate at once, and both would have installed a tap the moment the
//! permission was granted.
//!
//! An advisory lock (`flock`) rather than a marker file, for the reason the
//! Windows build uses a named mutex: the kernel drops it when the process ends,
//! however it ends, so a crash never leaves GlowKey unable to start.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::Duration;

/// `~/Library/Application Support/GlowKey/glowkey.lock`, beside the settings
/// file both identities already share.
fn lock_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/GlowKey/glowkey.lock"))
}

/// How long a second instance waits for the lock before deciding it is taken:
/// twenty tries a tenth of a second apart, two seconds in all.
const CLAIM_ATTEMPTS: u32 = 20;
const CLAIM_RETRY: Duration = Duration::from_millis(100);

/// Holds the claim for the life of the process. Dropping it releases the lock.
pub(super) struct InstanceGuard(#[allow(dead_code)] Option<File>);

/// What [`claim`] found.
pub(super) enum Claim {
    /// This process is the only GlowKey.
    Claimed(InstanceGuard),
    /// Another GlowKey holds the lock; the process id it wrote, when readable.
    Taken(Option<u32>),
}

/// Claims the single-instance lock, or reports who holds it.
///
/// A lock that cannot be created at all (no home directory, an unwritable
/// folder) is not a reason to refuse to run: GlowKey without the guard is what
/// every earlier build was, and an input method that will not start is worse
/// than the rare double instance. So that case claims with no guard behind it.
pub(super) fn claim() -> Claim {
    let Some(path) = lock_path() else {
        return Claim::Claimed(InstanceGuard(None));
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(mut file) = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
    else {
        return Claim::Claimed(InstanceGuard(None));
    };
    // A short grace period before giving up. The install scripts `killall -9` the
    // running copy and launch the new one moments later; until the kernel has
    // reaped the old process its lock is still held, and the new build quitting
    // because the old one was slow to die would be this guard's own bug.
    let mut attempt = 0;
    let locked = loop {
        match file.try_lock() {
            Err(TryLockError::WouldBlock) if attempt < CLAIM_ATTEMPTS => {
                attempt += 1;
                std::thread::sleep(CLAIM_RETRY);
            }
            other => break other,
        }
    };
    match locked {
        Ok(()) => {
            // Our process id, for the second instance to name in its log line.
            // Written only once the lock is ours, so the holder is never
            // overwritten by the process that is about to exit.
            let _ = file.set_len(0);
            let _ = file.seek(SeekFrom::Start(0));
            let _ = write!(file, "{}", std::process::id());
            let _ = file.flush();
            Claim::Claimed(InstanceGuard(Some(file)))
        }
        Err(TryLockError::WouldBlock) => {
            let mut holder = String::new();
            let _ = file.read_to_string(&mut holder);
            Claim::Taken(holder.trim().parse().ok())
        }
        Err(TryLockError::Error(_)) => Claim::Claimed(InstanceGuard(None)),
    }
}
