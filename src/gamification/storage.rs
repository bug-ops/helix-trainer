//! Profile storage and persistence

use crate::config::json_store::QuarantineError;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use crate::config::data_dir::DataDir;
use crate::config::json_store::{Document, JsonStore, StorageError, write_atomic};
use crate::learning::review_log::ReviewEvent;
use crate::limits::{MAX_PROFILE_FILE_SIZE, MAX_REVIEW_LOG_FILE_SIZE};
use crate::security::{CappedReadError, private_fs};

use super::UserProfile;

const PROFILE_FILE_NAME: &str = "profile.json";
const REVIEW_LOG_FILE_NAME: &str = "review_log.jsonl";

/// What [`ReviewLogStorage::append`] did with a batch of events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewLogAppend {
    /// Every event is in the log.
    Appended,
    /// The batch would take the log over [`MAX_REVIEW_LOG_FILE_SIZE`] and was dropped.
    Full,
}

/// The append-only `review_log.jsonl`: one JSON object per line and attempt.
///
/// The application only ever appends to it, never reads it back, rewrites or truncates it, and
/// keeps it on this machine. Deleting the file is always safe.
///
/// # Examples
///
/// ```
/// use helix_trainer::gamification::{ReviewLogAppend, ReviewLogStorage};
///
/// let dir = tempfile::tempdir().unwrap();
/// let log = ReviewLogStorage::with_path(dir.path().join("review_log.jsonl"));
///
/// assert_eq!(log.append(&[]).unwrap(), ReviewLogAppend::Appended);
/// ```
#[derive(Debug, Clone)]
pub struct ReviewLogStorage {
    path: PathBuf,
    full_reported: Arc<AtomicBool>,
}

impl ReviewLogStorage {
    /// The log stored at `path`.
    pub fn with_path(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            full_reported: Arc::default(),
        }
    }

    /// Path of the log file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append `events`, one line each, creating the file (owner-private) when missing.
    ///
    /// A last line torn by an earlier crash is closed first, so it cannot swallow the first
    /// new event.
    ///
    /// # Errors
    ///
    /// Returns the underlying I/O error, and [`io::ErrorKind::InvalidInput`] when the path
    /// exists but is not a regular file.
    pub fn append(&self, events: &[ReviewEvent]) -> io::Result<ReviewLogAppend> {
        if events.is_empty() {
            return Ok(ReviewLogAppend::Appended);
        }
        let mut batch = Vec::new();
        for event in events {
            serde_json::to_writer(&mut batch, event)?;
            batch.push(b'\n');
        }

        // Opening a FIFO would block, so the file type is checked first
        match fs::metadata(&self.path) {
            Ok(metadata) if !metadata.is_file() => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the review log is not a regular file",
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        if let Some(parent) = self.path.parent() {
            private_fs::create_dir_all(parent)?;
        }
        let mut file = private_fs::open_append_file(&self.path)?;

        let len = file.metadata()?.len();
        if len > 0 {
            let mut last = [0_u8];
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
            if last != *b"\n" {
                batch.insert(0, b'\n');
            }
        }
        if len.saturating_add(batch.len() as u64) > MAX_REVIEW_LOG_FILE_SIZE {
            if !self.full_reported.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    limit = MAX_REVIEW_LOG_FILE_SIZE,
                    "the review log is full; no further reviews are captured"
                );
            }
            return Ok(ReviewLogAppend::Full);
        }
        file.write_all(&batch)?;
        Ok(ReviewLogAppend::Appended)
    }
}

/// Whether two files of equal length hold the same bytes; `a` is rewound first.
fn same_content(a: &mut fs::File, b: &mut fs::File) -> std::io::Result<bool> {
    a.rewind()?;
    let mut buf_a = [0u8; 8192];
    let mut buf_b = [0u8; 8192];
    loop {
        let n = a.read(&mut buf_a)?;
        if n == 0 {
            return Ok(b.read(&mut buf_b)? == 0);
        }
        let (Some(chunk_a), Some(chunk_b)) = (buf_a.get(..n), buf_b.get_mut(..n)) else {
            return Ok(false);
        };
        match b.read_exact(chunk_b) {
            Ok(()) if chunk_a == chunk_b => {}
            Ok(()) => return Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
            Err(e) => return Err(e),
        }
    }
}

/// Whether `a` and `b` are the same file (same device and inode); always
/// `false` where the platform exposes no such identity.
#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_file(_: &fs::Metadata, _: &fs::Metadata) -> bool {
    false
}

/// Whether `candidate` is a regular file of `source_len` bytes that is not
/// `source` itself, judged from metadata only (symlinks, FIFOs and hard links
/// to the source never qualify as an independent copy).
fn is_independent_copy_shape(
    candidate: &fs::Metadata,
    source: &fs::Metadata,
    source_len: u64,
) -> bool {
    candidate.is_file() && candidate.len() == source_len && !same_file(candidate, source)
}

/// Wrapper for profile serialization
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProfileData {
    profile: UserProfile,
}

/// Result of preserving an unreadable `profile.json` via [`ProfileStorage::quarantine`].
#[derive(Debug, Clone)]
pub enum QuarantineOutcome {
    /// The original file was copied to this path; the original is untouched.
    BackedUp(PathBuf),

    /// The backup could not be made; the original is untouched.
    Failed(Arc<QuarantineError>),
}

/// Whether `profile.json.prev` holds a profile that passes the full load path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousCopy {
    /// The previous copy loads cleanly and can be restored.
    Available,

    /// There is no previous copy, or it does not load.
    Unavailable,
}

/// Outcome of [`ProfileStorage::acquire_instance_lock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockStatus {
    /// This storage holds the lock, or locking is not possible here.
    Acquired,

    /// Another live process or storage holds the lock on this profile.
    OtherInstanceRunning,
}

/// Handles profile persistence to disk
///
/// Clones share one in-memory copy of the last profile text this process either loaded or
/// wrote successfully. [`ProfileStorage::save`] writes that text to `profile.json.prev`
/// before replacing `profile.json`, so the previous copy is never read back from disk and an
/// external edit or corruption of `profile.json` cannot overwrite the last good copy.
#[derive(Clone)]
pub struct ProfileStorage {
    store: JsonStore<ProfileData>,
    last_valid: Arc<Mutex<Option<Arc<str>>>>,
    instance_lock: Arc<Mutex<Option<fs::File>>>,
    review_log: ReviewLogStorage,
}

impl std::fmt::Debug for ProfileStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfileStorage")
            .field("path", &self.path())
            .field(
                "last_valid_bytes",
                &self.held_last_valid().as_ref().map(|text| text.len()),
            )
            .finish()
    }
}

impl ProfileStorage {
    /// Create storage for `profile.json` in `data_dir`.
    ///
    /// When the data directory moved (macOS), [`ProfileStorage::load`] first
    /// copies the profile from the previous directory if the new one has
    /// none; a failed copy is a load failure, so the caller never replaces
    /// an untransferred profile with a default one.
    pub fn in_data_dir(data_dir: &DataDir) -> Self {
        Self {
            store: JsonStore::new(
                data_dir.file(PROFILE_FILE_NAME),
                Document::Profile,
                MAX_PROFILE_FILE_SIZE,
            )
            .migrating_from(data_dir.legacy_file(PROFILE_FILE_NAME)),
            last_valid: Arc::default(),
            instance_lock: Arc::default(),
            review_log: ReviewLogStorage::with_path(data_dir.file(REVIEW_LOG_FILE_NAME)),
        }
    }

    /// Create storage with custom path
    pub fn with_path<P: AsRef<Path>>(path: P) -> Self {
        Self {
            store: JsonStore::new(path.as_ref(), Document::Profile, MAX_PROFILE_FILE_SIZE),
            last_valid: Arc::default(),
            instance_lock: Arc::default(),
            review_log: ReviewLogStorage::with_path(
                path.as_ref().with_file_name(REVIEW_LOG_FILE_NAME),
            ),
        }
    }

    /// Create storage backed by a unique file under a process-lifetime temp directory.
    ///
    /// This is the single safe default for test fixtures: every call returns a
    /// distinct path, so it can never collide with the real
    /// `helix-trainer/profile.json` or with another test's storage, even
    /// under parallel `cargo nextest` execution. All test fixture builders (
    /// `src/testing/app_state.rs` and the per-file `create_test_state()` helpers)
    /// must construct `ProfileStorage` through this function, never from the real
    /// data directory — a test that reaches a save call with it would silently
    /// overwrite the developer's real progress data.
    ///
    /// The backing temp directory is intentionally never cleaned up mid-process
    /// (it outlives any single test), relying on the OS to reclaim it; this mirrors
    /// the tradeoff every other `tempfile::TempDir`-based test already makes, just
    /// centralized instead of per-call-site.
    ///
    /// # Panics
    ///
    /// Panics if the shared temporary directory cannot be created.
    #[cfg(test)]
    pub fn for_test() -> Self {
        use std::sync::OnceLock;
        use std::sync::atomic::{AtomicU64, Ordering};

        static TEST_DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
        static FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

        let dir = TEST_DIR.get_or_init(|| tempfile::TempDir::new().expect("create test temp dir"));
        let id = FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        Self::with_path(dir.path().join(format!("profile-{id}.json")))
    }

    /// Load profile from disk
    ///
    /// Returns a new profile only if the file does not exist. The stored
    /// `level` is recomputed from `total_xp` and unknown achievement ids are
    /// dropped.
    ///
    /// # Errors
    ///
    /// Returns error if the path exists but cannot be read (not a regular
    /// file, over `MAX_PROFILE_FILE_SIZE`, I/O failure) or parsed
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use helix_trainer::gamification::ProfileStorage;
    ///
    /// let storage = ProfileStorage::with_path("profile.json");
    /// let profile = storage.load().unwrap();
    /// println!("Level: {}", profile.level());
    /// ```
    pub fn load(&self) -> Result<UserProfile, StorageError> {
        let loaded = self.store.load_with_source();
        let mut held = self.held_last_valid();
        match loaded {
            Ok(Some((mut data, text))) => {
                data.profile.finish_load();
                *held = Some(text.into());
                Ok(data.profile)
            }
            Ok(None) => Ok(UserProfile::new()),
            Err(e) => {
                *held = None;
                Err(e)
            }
        }
    }

    fn held_last_valid(&self) -> MutexGuard<'_, Option<Arc<str>>> {
        self.last_valid
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Path of the previous profile copy kept next to `profile.json`.
    fn previous_path(&self) -> PathBuf {
        self.path().with_added_extension("prev")
    }

    /// Loads `profile.json.prev` through the same path as `profile.json` (size cap, lenient
    /// card loader, level recomputation), returning the profile and the text it came from.
    fn load_previous(&self) -> Result<(UserProfile, String), StorageError> {
        let path = self.previous_path();
        let store = JsonStore::<ProfileData>::new(&path, Document::Profile, MAX_PROFILE_FILE_SIZE);
        match store.load_with_source()? {
            Some((mut data, text)) => {
                data.profile.finish_load();
                Ok((data.profile, text))
            }
            None => Err(StorageError::Read {
                doc: Document::Profile,
                path,
                source: CappedReadError::Io(std::io::ErrorKind::NotFound.into()),
            }),
        }
    }

    /// Whether `profile.json.prev` exists and loads, i.e. whether
    /// [`ProfileStorage::restore_previous`] can succeed right now.
    ///
    /// Offered next to Start fresh when the current profile is quarantined.
    #[must_use]
    pub fn previous_copy(&self) -> PreviousCopy {
        match self.load_previous() {
            Ok(_) => PreviousCopy::Available,
            Err(e) => {
                tracing::debug!(
                    error = %crate::security::error_chain(&e),
                    "No restorable previous profile copy"
                );
                PreviousCopy::Unavailable
            }
        }
    }

    /// Replace an unreadable profile with its previous copy, keeping the backup.
    ///
    /// Requires the unreadable file to have a backup (an identical existing one is reused),
    /// then re-validates `profile.json.prev` through the full load path at this moment (it
    /// may have changed since [`ProfileStorage::previous_copy`]) and writes exactly the
    /// validated text to `profile.json` atomically. On any failure every file is left as it
    /// was.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::NoBackup`] when no backup could be made, a read or parse
    /// error when the previous copy is missing or invalid, and [`StorageError::Write`] when
    /// `profile.json` cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{ProfileStorage, UserProfile};
    ///
    /// let dir = tempfile::tempdir().unwrap();
    /// let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
    /// let mut profile = UserProfile::new();
    /// profile.add_xp(500);
    /// storage.save(&profile).unwrap();
    /// storage.save(&UserProfile::new()).unwrap();
    /// std::fs::write(storage.path(), "{broken").unwrap();
    ///
    /// let restored = storage.restore_previous().unwrap();
    /// assert_eq!(restored.total_xp(), 500);
    /// assert_eq!(storage.load().unwrap().total_xp(), 500);
    /// ```
    pub fn restore_previous(&self) -> Result<UserProfile, StorageError> {
        if let QuarantineOutcome::Failed(source) = self.quarantine() {
            return Err(StorageError::NoBackup {
                doc: Document::Profile,
                source,
            });
        }
        let (profile, text) = self.load_previous()?;
        let mut held = self.held_last_valid();
        self.store.write(&text)?;
        *held = Some(text.into());
        Ok(profile)
    }

    /// Copy an unreadable profile file to `profile.json.corrupt-<timestamp>`
    /// so its contents survive whatever the application does next.
    ///
    /// When a byte-identical `profile.json.corrupt-*` already exists, no new
    /// copy is made and that backup's path is returned, so repeated launches
    /// with the same broken file keep a single backup.
    ///
    /// Never modifies or deletes the original. A name collision (two
    /// quarantines in the same second) gets a numeric suffix. Anything that
    /// is not a regular file is not copied (reading it could block or never
    /// end).
    pub fn quarantine(&self) -> QuarantineOutcome {
        match self.try_quarantine() {
            Ok(path) => QuarantineOutcome::BackedUp(path),
            Err(e) => QuarantineOutcome::Failed(Arc::new(e)),
        }
    }

    fn try_quarantine(&self) -> Result<PathBuf, QuarantineError> {
        let metadata = match fs::metadata(self.path()) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return self.untransferred_legacy().ok_or(QuarantineError::Missing);
            }
            Err(e) => return Err(e.into()),
        };
        if !metadata.is_file() {
            return Err(QuarantineError::NotRegularFile);
        }
        let mut source = fs::File::open(self.path())?;
        if !source.metadata()?.is_file() {
            return Err(QuarantineError::NotRegularFile);
        }
        if let Some(existing) = self.find_identical_backup(&mut source) {
            return Ok(existing);
        }
        source.rewind()?;

        let stamp = crate::time::Timestamp::now().file_stamp();
        let mut attempt = 0u32;
        let (backup_path, mut backup) = loop {
            let extension = if attempt == 0 {
                format!("corrupt-{stamp}")
            } else {
                format!("corrupt-{stamp}-{attempt}")
            };
            let candidate = self.path().with_added_extension(extension);
            match private_fs::create_new_file(&candidate) {
                Ok(file) => break (candidate, file),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    attempt = attempt.saturating_add(1);
                }
                Err(e) => return Err(e.into()),
            }
        };

        let copied = std::io::copy(&mut source, &mut backup).and_then(|_| backup.sync_all());
        if let Err(e) = copied {
            let _ = fs::remove_file(&backup_path);
            return Err(e.into());
        }
        Ok(backup_path)
    }

    /// The previous-location file when it exists but could not be copied into
    /// place: it is untouched, so it serves as the backup of the data that
    /// failed to migrate.
    fn untransferred_legacy(&self) -> Option<PathBuf> {
        self.store
            .legacy_path()
            .filter(|legacy| fs::symlink_metadata(legacy).is_ok())
            .map(Path::to_path_buf)
    }

    /// An existing `<file>.corrupt-*` sibling that is byte-identical to
    /// `source`, so repeated launches with the same unreadable file do not pile
    /// up copies. Unreadable candidates are skipped (the caller then makes a
    /// fresh copy, the safe direction). Only independent regular files count:
    /// a symlink or hard link to the source, or a FIFO, is never a backup, and
    /// candidates are inspected with `lstat` before being opened.
    fn find_identical_backup(&self, source: &mut fs::File) -> Option<PathBuf> {
        let prefix = format!("{}.corrupt-", self.path().file_name()?.to_str()?);
        let source_meta = source.metadata().ok()?;
        let source_len = source_meta.len();
        let mut candidates: Vec<PathBuf> = fs::read_dir(self.path().parent()?)
            .ok()?
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
            .map(|entry| entry.path())
            .collect();
        candidates.sort();
        candidates.into_iter().find(|candidate| {
            let is_candidate =
                |meta: &fs::Metadata| is_independent_copy_shape(meta, &source_meta, source_len);
            fs::symlink_metadata(candidate).is_ok_and(|meta| is_candidate(&meta))
                && fs::File::open(candidate)
                    .and_then(|mut file| {
                        if !is_candidate(&file.metadata()?) {
                            return Ok(false);
                        }
                        same_content(source, &mut file)
                    })
                    .unwrap_or(false)
        })
    }

    /// Replace an unreadable profile with a new default one, keeping its backup.
    ///
    /// The unreadable file is first quarantined (an identical existing backup
    /// is reused), and only when a backup exists on disk is `profile.json`
    /// overwritten with a fresh [`UserProfile`]; unreadable data is never
    /// replaced without a copy. The caller then adopts the returned profile
    /// and re-enables saving.
    ///
    /// # Errors
    ///
    /// Returns an error, leaving the file untouched, when no backup could be
    /// made (including when there is no profile file), or when the new
    /// profile cannot be written.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::ProfileStorage;
    ///
    /// let dir = tempfile::tempdir().unwrap();
    /// let path = dir.path().join("profile.json");
    /// std::fs::write(&path, "{broken").unwrap();
    ///
    /// let storage = ProfileStorage::with_path(&path);
    /// assert!(storage.load().is_err());
    /// let fresh = storage.start_fresh().unwrap();
    /// assert_eq!(fresh.level(), 1);
    /// assert_eq!(storage.load().unwrap().level(), 1);
    /// ```
    pub fn start_fresh(&self) -> Result<UserProfile, StorageError> {
        if let QuarantineOutcome::Failed(source) = self.quarantine() {
            return Err(StorageError::NoBackup {
                doc: Document::Profile,
                source,
            });
        }
        let profile = UserProfile::new();
        self.save(&profile)?;
        Ok(profile)
    }

    /// Save profile to disk
    ///
    /// Creates parent directory if needed. Writes to a temporary file in the
    /// same directory, `fsync`s it, and renames it into place: `fs::rename`
    /// is atomic on the same filesystem on both POSIX and Windows, so a
    /// crash or kill mid-write can never leave a truncated or
    /// partially-written `profile.json` behind — a reader always sees
    /// either the old file or the fully-written new one, and this guarantee
    /// holds regardless of power loss too. On Unix, the parent directory is
    /// additionally `fsync`'d after the rename, so the directory-entry
    /// update itself (not just the file's contents) is durable across a
    /// power loss, not only a process crash or kill.
    ///
    /// # Errors
    ///
    /// Returns error if the file cannot be written, synced, or renamed
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use helix_trainer::gamification::{ProfileStorage, UserProfile};
    ///
    /// let storage = ProfileStorage::with_path("profile.json");
    /// let mut profile = UserProfile::new();
    /// profile.add_xp(100);
    /// storage.save(&profile).unwrap();
    /// ```
    pub fn save(&self, profile: &UserProfile) -> Result<(), StorageError> {
        let text = self.store.serialize(&ProfileData {
            profile: profile.clone(),
        })?;
        {
            // One lock across rotate, write and update, so clones saving concurrently never
            // interleave and `.prev` always parses.
            let mut held = self.held_last_valid();
            if let Some(last_valid) = held.as_ref() {
                // Best effort: a failed rotation must not block the save itself.
                if let Err(e) = write_atomic(&self.previous_path(), last_valid.as_bytes()) {
                    tracing::warn!(
                        error = %e,
                        "Failed to keep the previous profile copy"
                    );
                }
            }
            self.store.write(&text)?;
            *held = Some(text.into());
        }

        Ok(())
    }

    /// The review log kept next to the profile.
    ///
    /// It is independent of the profile's lifecycle: starting fresh and quarantine leave it
    /// alone.
    #[must_use]
    pub fn review_log(&self) -> &ReviewLogStorage {
        &self.review_log
    }

    /// Append `events` to the review log, logging a failure instead of returning it.
    pub(crate) fn record_reviews(&self, events: &[ReviewEvent]) {
        if let Err(error) = self.review_log.append(events) {
            tracing::warn!(
                %error,
                dropped = events.len(),
                "failed to append to the review log"
            );
        }
    }

    /// Path of the lock file that sits alongside the profile file.
    fn lock_path(&self) -> PathBuf {
        self.path().with_added_extension("lock")
    }

    /// Take the advisory single-instance lock on `profile.json.lock`.
    ///
    /// The lock is held by this storage and its clones until the last of them is dropped or
    /// the process exits, so a crash leaves nothing stale behind. It blocks no writes: it
    /// only tells the user that two instances share one profile, where the last save wins.
    /// An error other than "already locked" is logged and counts as acquired, so a
    /// filesystem without locks never warns.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{LockStatus, ProfileStorage};
    ///
    /// let path = std::env::temp_dir().join("doc-lock-profile.json");
    /// let first = ProfileStorage::with_path(&path);
    /// assert_eq!(first.acquire_instance_lock(), LockStatus::Acquired);
    /// assert_eq!(first.clone().acquire_instance_lock(), LockStatus::Acquired);
    ///
    /// let second = ProfileStorage::with_path(&path);
    /// assert_eq!(second.acquire_instance_lock(), LockStatus::OtherInstanceRunning);
    /// ```
    pub fn acquire_instance_lock(&self) -> LockStatus {
        let mut held = self
            .instance_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if held.is_some() {
            return LockStatus::Acquired;
        }

        let lock_path = self.lock_path();
        let opened = lock_path
            .parent()
            .filter(|parent| !parent.is_empty())
            .map_or(Ok(()), private_fs::create_dir_all)
            .and_then(|()| private_fs::open_lock_file(&lock_path));
        let file = match opened {
            Ok(file) => file,
            Err(error) => {
                tracing::warn!(%error, "Cannot open the instance lock file");
                return LockStatus::Acquired;
            }
        };
        match file.try_lock() {
            Ok(()) => *held = Some(file),
            Err(fs::TryLockError::WouldBlock) => return LockStatus::OtherInstanceRunning,
            Err(fs::TryLockError::Error(error)) => {
                tracing::warn!(%error, "Cannot lock the instance lock file");
            }
        }
        LockStatus::Acquired
    }

    /// Check if profile file exists
    pub fn exists(&self) -> bool {
        self.store.exists()
    }

    /// Delete profile file
    ///
    /// The lock file stays: removing it would let a second instance lock a new file while
    /// this one still holds the old one.
    ///
    /// # Errors
    ///
    /// Returns error if file exists but cannot be deleted
    pub fn delete(&self) -> Result<(), StorageError> {
        if self.exists() {
            fs::remove_file(self.path()).map_err(|source| StorageError::Delete {
                doc: Document::Profile,
                path: self.path().to_path_buf(),
                source,
            })?;
        }
        remove_companion_file(&self.previous_path(), "previous profile copy");
        *self.held_last_valid() = None;
        Ok(())
    }

    /// Get file path
    pub fn path(&self) -> &Path {
        self.store.path()
    }
}

/// Best-effort removal of a file kept next to the profile: a missing file is fine, any other
/// failure is logged (the I/O message carries no path) and does not fail the caller.
fn remove_companion_file(path: &Path, what: &str) {
    if let Err(e) = fs::remove_file(path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %crate::security::error_chain(&e), "Failed to remove the {what}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::assert_matches;
    use tempfile::TempDir;

    #[test]
    fn test_save_and_load() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("profile.json");
        let storage = ProfileStorage::with_path(&file_path);

        // Create profile
        let mut profile = UserProfile::new();
        profile.add_xp(100);
        profile.current_streak = 5;

        // Save
        storage.save(&profile).unwrap();
        assert!(storage.exists());

        // Load
        let loaded = storage.load().unwrap();
        assert_eq!(loaded.level(), profile.level());
        assert_eq!(loaded.total_xp, profile.total_xp);
        assert_eq!(loaded.current_streak, profile.current_streak);
    }

    #[test]
    fn test_load_malformed_last_challenge_date_keeps_rest_of_profile() {
        for malformed in [
            serde_json::json!("not-a-date"),
            serde_json::json!(12345),
            serde_json::json!([1, 2]),
            serde_json::json!({"a": 1}),
        ] {
            let temp_dir = TempDir::new().unwrap();
            let file_path = temp_dir.path().join("profile.json");
            let storage = ProfileStorage::with_path(&file_path);

            let mut profile = UserProfile::new();
            profile.add_xp(100);
            profile.challenge_progress.all_time_best_score = 42;
            storage.save(&profile).unwrap();

            let mut json: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&file_path).unwrap()).unwrap();
            json["profile"]["challenge_progress"]["last_challenge_date"] = malformed.clone();
            fs::write(&file_path, json.to_string()).unwrap();

            let loaded = storage
                .load()
                .unwrap_or_else(|e| panic!("{malformed}: {e}"));
            assert_eq!(
                loaded.challenge_progress.last_challenge_date,
                crate::gamification::ChallengeDay::Unreadable
            );
            assert_eq!(loaded.challenge_progress.all_time_best_score, 42);
            assert_eq!(loaded.total_xp, profile.total_xp);
        }
    }

    #[test]
    fn test_load_oversized_file_rejected() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("profile.json");
        let storage = ProfileStorage::with_path(&file_path);

        // Otherwise-valid JSON padded with an oversized unknown field: since
        // `ProfileData` doesn't `deny_unknown_fields`, `serde_json` would
        // happily parse this and ignore "padding" if the size guard weren't
        // there first. This proves the rejection below comes from the size
        // cap, not from a JSON parse failure that a smaller-but-still-broken
        // payload would trigger regardless of the cap.
        let mut value = serde_json::to_value(&ProfileData {
            profile: UserProfile::new(),
        })
        .unwrap();
        value["padding"] = serde_json::Value::String(
            "a".repeat(usize::try_from(MAX_PROFILE_FILE_SIZE).expect("fits in usize") + 1),
        );
        let oversized = serde_json::to_string(&value).unwrap();
        assert!(oversized.len() as u64 > MAX_PROFILE_FILE_SIZE);
        fs::write(&file_path, &oversized).unwrap();

        let err = storage
            .load()
            .expect_err("an oversized profile file must be rejected");
        assert!(
            err.to_string().contains("too large"),
            "expected a 'too large' error, got: {err}"
        );
    }

    #[test]
    fn test_load_nonexistent_returns_new_profile() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("nonexistent.json");
        let storage = ProfileStorage::with_path(&file_path);

        let profile = storage.load().unwrap();
        assert_eq!(profile.level(), 1);
        assert_eq!(profile.total_xp, 0);
    }

    #[test]
    fn test_delete() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("profile.json");
        let storage = ProfileStorage::with_path(&file_path);

        // Save
        let profile = UserProfile::new();
        storage.save(&profile).unwrap();
        assert!(storage.exists());

        // Delete
        storage.delete().unwrap();
        assert!(!storage.exists());
    }

    #[test]
    fn test_delete_nonexistent_ok() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("nonexistent.json");
        let storage = ProfileStorage::with_path(&file_path);

        // Should not error
        storage.delete().unwrap();
    }

    #[test]
    fn test_creates_parent_directory() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir
            .path()
            .join("nested")
            .join("dir")
            .join("profile.json");
        let storage = ProfileStorage::with_path(&file_path);

        let profile = UserProfile::new();
        storage.save(&profile).unwrap();

        assert!(storage.exists());
    }

    #[test]
    fn test_serialization_format() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("profile.json");
        let storage = ProfileStorage::with_path(&file_path);

        let mut profile = UserProfile::new();
        profile.add_xp(100);

        storage.save(&profile).unwrap();

        // Read raw JSON
        let json = fs::read_to_string(&file_path).unwrap();
        assert!(json.contains("\"profile\""));
        assert!(
            !json.contains("\"level\""),
            "the level is derived and never written"
        );
        assert!(json.contains("\"total_xp\""));
    }

    #[test]
    fn a_second_storage_sees_the_lock_until_the_last_clone_drops() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("profile.json");
        let first = ProfileStorage::with_path(&path);
        let second = ProfileStorage::with_path(&path);

        assert_eq!(first.acquire_instance_lock(), LockStatus::Acquired);
        let clone = first.clone();
        assert_eq!(clone.acquire_instance_lock(), LockStatus::Acquired);
        drop(first);
        assert_eq!(
            second.acquire_instance_lock(),
            LockStatus::OtherInstanceRunning
        );

        drop(clone);
        assert_eq!(second.acquire_instance_lock(), LockStatus::Acquired);
    }

    #[test]
    fn a_leftover_lock_file_is_kept_and_does_not_block() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path().join("profile.json"));
        fs::write(storage.lock_path(), "12345").unwrap();

        assert_eq!(storage.acquire_instance_lock(), LockStatus::Acquired);
        storage.delete().unwrap();

        let lock_path = storage.lock_path();
        // Windows locks are mandatory: the file is unreadable while held.
        drop(storage);
        assert_eq!(fs::read_to_string(lock_path).unwrap(), "12345");
    }

    #[test]
    fn saving_does_not_create_the_lock_file() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path().join("profile.json"));

        storage.save(&UserProfile::new()).unwrap();

        assert!(!storage.lock_path().exists());
    }

    fn saved_profile_json(storage: &ProfileStorage, profile: &UserProfile) -> serde_json::Value {
        storage.save(profile).unwrap();
        serde_json::from_str(&fs::read_to_string(storage.path()).unwrap()).unwrap()
    }

    /// FR-004 (#440): an achievement id written by a newer version is
    /// ignored; the rest of the profile still loads.
    #[test]
    fn test_load_ignores_unknown_achievement_ids() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path().join("profile.json"));
        let mut profile = UserProfile::new();
        profile.add_xp(300);
        let mut json = saved_profile_json(&storage, &profile);
        json["profile"]["achievements_unlocked"] =
            serde_json::json!(["Streak7Days", "FutureAchievement", 42]);
        fs::write(storage.path(), json.to_string()).unwrap();

        let loaded = storage.load().unwrap();

        assert_eq!(loaded.total_xp, 300);
        assert_eq!(loaded.achievements_unlocked.len(), 1);
        assert!(loaded.has_achievement(&crate::gamification::AchievementId::Streak7Days));
    }

    fn review_event() -> ReviewEvent {
        serde_json::from_str(r#"{"at":"2026-01-15T23:00:00Z","command":"d","rating":"good"}"#)
            .unwrap()
    }

    /// #638: the log sits next to the profile, only grows, and closes a torn last line.
    #[test]
    fn test_review_log_appends_after_a_torn_line() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path().join("profile.json"));
        let log = storage.review_log();
        assert_eq!(log.path(), temp_dir.path().join("review_log.jsonl"));

        log.append(&[review_event()]).unwrap();
        let mut torn = fs::read(log.path()).unwrap();
        torn.extend_from_slice(br#"{"at":"#);
        fs::write(log.path(), &torn).unwrap();
        log.append(&[review_event(), review_event()]).unwrap();

        let written = fs::read(log.path()).unwrap();
        assert!(written.starts_with(&torn));
        let parsed = crate::learning::review_log::parse_review_log(written.as_slice());
        assert_eq!(parsed.events.len(), 3);
        assert_eq!(parsed.malformed, 1);
    }

    #[test]
    fn test_review_log_is_never_grown_past_its_cap() {
        let temp_dir = TempDir::new().unwrap();
        let log = ReviewLogStorage::with_path(temp_dir.path().join("review_log.jsonl"));
        let file = fs::File::create(log.path()).unwrap();
        file.set_len(MAX_REVIEW_LOG_FILE_SIZE - 10).unwrap();
        drop(file);

        assert_eq!(
            log.append(&[review_event()]).unwrap(),
            ReviewLogAppend::Full
        );

        let len = fs::metadata(log.path()).unwrap().len();
        assert_eq!(len, MAX_REVIEW_LOG_FILE_SIZE - 10);
    }

    #[test]
    fn test_review_log_refuses_a_directory_in_its_place() {
        let temp_dir = TempDir::new().unwrap();
        let log = ReviewLogStorage::with_path(temp_dir.path());

        let error = log.append(&[review_event()]).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[cfg(unix)]
    #[test]
    fn test_review_log_is_owner_private() {
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = TempDir::new().unwrap();
        let log = ReviewLogStorage::with_path(temp_dir.path().join("review_log.jsonl"));

        log.append(&[review_event()]).unwrap();

        let mode = fs::metadata(log.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    /// A profile document whose sets and maps list their members in the given order.
    fn profile_text_in_order(reverse: bool) -> String {
        let ordered = |mut items: Vec<String>| {
            if reverse {
                items.reverse();
            }
            items.join(",")
        };
        let card: serde_json::Value = serde_json::from_str::<serde_json::Value>(include_str!(
            "../../tests/fixtures/fsrs6_profile_performance.json"
        ))
        .unwrap()["x"]
            .clone();
        let completion = |id: &str| {
            format!(
                r#""{id}":{{"scenario_id":"{id}","attempts":1,"best_score":90,"perfect_count":0,"total_xp_earned":10,"first_attempt":"2026-01-10T10:00:00Z","last_attempt":"2026-01-10T10:00:00Z","mastery_level":"Learning","attempts_today":1,"last_attempt_date":"2026-01-10"}}"#
            )
        };
        let names = ["a_001", "b_001", "c_001", "d_001", "e_001", "f_001"];
        let quoted = |items: &[&str]| ordered(items.iter().map(|i| format!("\"{i}\"")).collect());

        let collections = [
            (
                "@achievements",
                format!(
                    "[{}]",
                    quoted(&["Streak7Days", "Streak30Days", "FirstPerfect", "Flash"])
                ),
            ),
            (
                "@difficulties",
                format!("[{}]", quoted(&["beginner", "intermediate", "advanced"])),
            ),
            (
                "@cards",
                format!(
                    "{{{}}}",
                    ordered(
                        ["b", "d", "e", "w", "x", "y"]
                            .iter()
                            .map(|command| format!("\"{command}\":{card}"))
                            .collect()
                    )
                ),
            ),
            (
                "@completions",
                format!(
                    "{{{}}}",
                    ordered(names.iter().map(|id| completion(id)).collect())
                ),
            ),
            (
                "@commands",
                format!("[{}]", quoted(&["b", "d", "e", "w", "x", "y"])),
            ),
        ];

        let mut profile = serde_json::to_value(UserProfile::new()).unwrap();
        profile["last_activity"] = "2026-01-10T10:00:00Z".into();
        profile["last_quest_refresh"] = "2026-01-10T10:00:00Z".into();
        profile["achievements_unlocked"] = "@achievements".into();
        profile["difficulties_completed"] = "@difficulties".into();
        profile["performance_data"] = "@cards".into();
        profile["scenario_history"] = serde_json::json!({ "completions": "@completions" });
        profile["daily_quests"] = serde_json::json!([{
            "id": "quest_explore",
            "quest_type": {"Exploration": {"target_commands": 9, "commands_used": "@commands"}},
            "description": "Explore",
            "difficulty": "Medium",
            "xp_reward": 40
        }]);

        collections.iter().fold(
            serde_json::json!({ "profile": profile }).to_string(),
            |text, (marker, value)| text.replace(&format!("\"{marker}\""), value),
        )
    }

    /// #669: the order in which sets and maps were filled does not reach the file.
    #[test]
    fn test_equal_content_serializes_to_equal_bytes() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path().join("profile.json"));
        let saved = |reverse| {
            fs::write(storage.path(), profile_text_in_order(reverse)).unwrap();
            let profile = storage.load().unwrap();
            assert_eq!(profile.performance_data().len(), 6);
            assert_eq!(profile.achievements_unlocked().len(), 4);
            storage.save(&profile).unwrap();
            fs::read_to_string(storage.path()).unwrap()
        };

        assert_eq!(saved(false), saved(true));
    }

    /// #667: a profile saved by an editor that adds a byte order mark is not quarantined.
    #[test]
    fn test_load_skips_a_byte_order_mark() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path().join("profile.json"));
        let mut profile = UserProfile::new();
        profile.add_xp(300);
        let json = saved_profile_json(&storage, &profile);
        fs::write(storage.path(), format!("\u{feff}{json}")).unwrap();

        let loaded = storage.load().unwrap();

        assert_eq!(loaded.total_xp, 300);
    }

    /// #450: a stored level inconsistent with `total_xp` is silently corrected.
    #[test]
    fn test_load_recomputes_level_from_total_xp() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path().join("profile.json"));
        let mut json = saved_profile_json(&storage, &UserProfile::new());
        json["profile"]["level"] = serde_json::json!(50);
        fs::write(storage.path(), json.to_string()).unwrap();
        assert_eq!(storage.load().unwrap().level(), 1);

        json["profile"]["level"] = serde_json::json!(1);
        json["profile"]["total_xp"] = serde_json::json!(1_000_000u64);
        fs::write(storage.path(), json.to_string()).unwrap();
        assert_eq!(
            storage.load().unwrap().level(),
            crate::gamification::XPCalculator::level_from_xp(1_000_000)
        );
    }

    #[test]
    fn test_quarantine_copies_without_touching_original_and_names_are_unique() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("profile.json");
        let storage = ProfileStorage::with_path(&path);
        fs::write(&path, "{broken-a").unwrap();
        let first = storage.quarantine();
        fs::write(&path, "{broken-b").unwrap();
        let second = storage.quarantine();

        let (QuarantineOutcome::BackedUp(a), QuarantineOutcome::BackedUp(b)) = (first, second)
        else {
            panic!("both quarantines should succeed");
        };
        assert_ne!(a, b);
        for (backup, content) in [(&a, "{broken-a"), (&b, "{broken-b")] {
            assert!(
                backup
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("profile.json.corrupt-")
            );
            assert_eq!(fs::read_to_string(backup).unwrap(), content);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken-b");
    }

    fn backups_in(dir: &Path) -> Vec<PathBuf> {
        let mut paths: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().contains(".corrupt-"))
            .collect();
        paths.sort();
        paths
    }

    #[test]
    fn test_quarantine_skips_copy_when_identical_backup_exists() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::write(&path, "{broken").unwrap();
        let storage = ProfileStorage::with_path(&path);

        let first = storage.quarantine();
        let second = storage.quarantine();

        assert_matches!(first, QuarantineOutcome::BackedUp(_));
        std::assert_matches!((&first, &second), (QuarantineOutcome::BackedUp(a), QuarantineOutcome::BackedUp(b)) if a == b);
        assert_eq!(backups_in(dir.path()).len(), 1);
    }

    #[test]
    fn test_quarantine_copies_again_when_content_differs() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        let storage = ProfileStorage::with_path(&path);
        fs::write(&path, "{broken-a").unwrap();
        storage.quarantine();
        fs::write(&path, "{much-longer-broken").unwrap();

        let QuarantineOutcome::BackedUp(second) = storage.quarantine() else {
            panic!("expected a backup");
        };

        assert_eq!(backups_in(dir.path()).len(), 2);
        assert_eq!(fs::read_to_string(second).unwrap(), "{much-longer-broken");
    }

    #[test]
    fn test_quarantine_dedup_handles_files_larger_than_one_read_buffer() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        let storage = ProfileStorage::with_path(&path);
        let mut body = "x".repeat(20_000);
        fs::write(&path, &body).unwrap();
        storage.quarantine();
        body.replace_range(19_999.., "y");
        fs::write(&path, &body).unwrap();

        let QuarantineOutcome::BackedUp(second) = storage.quarantine() else {
            panic!("expected a backup");
        };

        assert_eq!(backups_in(dir.path()).len(), 2);
        assert_eq!(fs::read_to_string(second).unwrap(), body);
    }

    #[test]
    fn test_start_fresh_keeps_backup_and_writes_new_profile() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::write(&path, "{broken").unwrap();
        let storage = ProfileStorage::with_path(&path);
        assert!(storage.load().is_err());
        storage.quarantine();

        let fresh = storage.start_fresh().unwrap();

        assert_eq!(fresh.level(), 1);
        assert_eq!(storage.load().unwrap().total_xp, 0);
        let backups = backups_in(dir.path());
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), "{broken");
    }

    #[test]
    fn test_start_fresh_makes_a_backup_when_none_exists_yet() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::write(&path, "{broken").unwrap();

        ProfileStorage::with_path(&path).start_fresh().unwrap();

        assert_eq!(backups_in(dir.path()).len(), 1);
    }

    #[test]
    fn test_start_fresh_refuses_without_a_profile_file_to_back_up() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));

        assert!(storage.start_fresh().is_err());
        assert!(!storage.exists());
    }

    #[test]
    fn test_start_fresh_refuses_a_non_regular_path() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::create_dir(&path).unwrap();

        assert!(ProfileStorage::with_path(&path).start_fresh().is_err());
        assert!(path.is_dir());
    }

    fn backed_up_path(outcome: QuarantineOutcome) -> PathBuf {
        let QuarantineOutcome::BackedUp(path) = outcome else {
            panic!("expected a backup, got {outcome:?}");
        };
        path
    }

    #[cfg(unix)]
    #[test]
    fn test_quarantine_ignores_a_symlink_to_the_original_as_backup() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::write(&path, "{broken").unwrap();
        let link = dir.path().join("profile.json.corrupt-00000000T000000");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        let storage = ProfileStorage::with_path(&path);

        let backup = backed_up_path(storage.quarantine());

        assert_ne!(backup, link);
        assert!(!fs::symlink_metadata(&backup).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&backup).unwrap(), "{broken");
    }

    #[cfg(unix)]
    #[test]
    fn test_start_fresh_with_symlinked_backup_keeps_the_original_bytes() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::write(&path, "{broken").unwrap();
        let link = dir.path().join("profile.json.corrupt-00000000T000000");
        std::os::unix::fs::symlink(&path, &link).unwrap();

        ProfileStorage::with_path(&path).start_fresh().unwrap();

        let independent: Vec<_> = backups_in(dir.path())
            .into_iter()
            .filter(|p| !fs::symlink_metadata(p).unwrap().is_symlink())
            .collect();
        assert_eq!(independent.len(), 1);
        assert_eq!(fs::read_to_string(&independent[0]).unwrap(), "{broken");
    }

    #[cfg(unix)]
    #[test]
    fn test_quarantine_ignores_a_hard_link_to_the_original_as_backup() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::write(&path, "{broken").unwrap();
        let link = dir.path().join("profile.json.corrupt-00000000T000000");
        fs::hard_link(&path, &link).unwrap();

        let backup = backed_up_path(ProfileStorage::with_path(&path).quarantine());

        assert_ne!(backup, link);
    }

    #[cfg(unix)]
    #[test]
    fn test_quarantine_skips_a_fifo_candidate_without_blocking() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::write(&path, "{broken").unwrap();
        let fifo = dir.path().join("profile.json.corrupt-00000000T000000");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );

        let backup = backed_up_path(ProfileStorage::with_path(&path).quarantine());

        assert_ne!(backup, fifo);
        assert_eq!(fs::read_to_string(&backup).unwrap(), "{broken");
    }

    /// When the backup cannot be created the original must stay byte-identical.
    #[cfg(unix)]
    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_start_fresh_keeps_the_original_when_the_backup_fails() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::write(&path, "{broken").unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();
        let writable = fs::write(dir.path().join("probe"), "").is_ok();

        let result = ProfileStorage::with_path(&path).start_fresh();

        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        if writable {
            return;
        }
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
        assert!(backups_in(dir.path()).is_empty());
    }

    fn moved_data_dir(root: &Path) -> DataDir {
        DataDir::resolve_for(true, Some(root.join("xdg")), Some(root.join("os"))).unwrap()
    }

    fn legacy_profile_path(root: &Path) -> PathBuf {
        root.join("os").join("helix-trainer").join("profile.json")
    }

    #[test]
    fn test_in_data_dir_migrates_legacy_profile_and_keeps_the_source() {
        let root = TempDir::new().unwrap();
        let data_dir = moved_data_dir(root.path());
        let mut profile = UserProfile::new();
        profile.add_xp(250);
        ProfileStorage::with_path(legacy_profile_path(root.path()))
            .save(&profile)
            .unwrap();

        let storage = ProfileStorage::in_data_dir(&data_dir);
        let loaded = storage.load().unwrap();

        assert_eq!(loaded.total_xp, 250);
        assert_eq!(storage.path(), data_dir.file("profile.json"));
        assert!(storage.exists());
        assert!(legacy_profile_path(root.path()).exists());
    }

    #[test]
    fn test_in_data_dir_prefers_new_profile_over_legacy() {
        let root = TempDir::new().unwrap();
        let data_dir = moved_data_dir(root.path());
        let mut old = UserProfile::new();
        old.add_xp(100);
        ProfileStorage::with_path(legacy_profile_path(root.path()))
            .save(&old)
            .unwrap();
        let mut new = UserProfile::new();
        new.add_xp(900);
        let storage = ProfileStorage::in_data_dir(&data_dir);
        ProfileStorage::with_path(storage.path())
            .save(&new)
            .unwrap();

        assert_eq!(storage.load().unwrap().total_xp, 900);
    }

    #[test]
    fn test_in_data_dir_does_not_migrate_backups_or_lock() {
        let root = TempDir::new().unwrap();
        let data_dir = moved_data_dir(root.path());
        let legacy = ProfileStorage::with_path(legacy_profile_path(root.path()));
        legacy.save(&UserProfile::new()).unwrap();
        let legacy_dir = legacy.path().parent().unwrap().to_path_buf();
        fs::write(legacy_dir.join("profile.json.corrupt-20260101T000000"), "x").unwrap();

        let storage = ProfileStorage::in_data_dir(&data_dir);
        storage.load().unwrap();

        let mut names: Vec<_> = fs::read_dir(storage.path().parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["profile.json"]);
    }

    /// A failed copy must surface as a load failure and leave no destination,
    /// so the caller can never overwrite untransferred data with a default.
    #[test]
    fn test_in_data_dir_failed_migration_is_a_load_error_without_destination() {
        let root = TempDir::new().unwrap();
        let data_dir = moved_data_dir(root.path());
        fs::create_dir_all(legacy_profile_path(root.path())).unwrap();

        let storage = ProfileStorage::in_data_dir(&data_dir);

        assert!(storage.load().is_err());
        assert!(!storage.exists());
    }

    /// A legacy profile that cannot be copied is itself the untouched backup,
    /// so "Start fresh" stays reachable and never loses it.
    #[test]
    fn test_unmigratable_legacy_profile_is_the_backup_and_start_fresh_works() {
        let root = TempDir::new().unwrap();
        let data_dir = moved_data_dir(root.path());
        let legacy = legacy_profile_path(root.path());
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        let oversized = usize::try_from(MAX_PROFILE_FILE_SIZE).unwrap() + 1;
        fs::write(&legacy, " ".repeat(oversized)).unwrap();
        let before = fs::read(&legacy).unwrap();
        let storage = ProfileStorage::in_data_dir(&data_dir);
        assert!(storage.load().is_err());

        assert_eq!(backed_up_path(storage.quarantine()), legacy);
        let fresh = storage.start_fresh().unwrap();

        assert_eq!(fresh.level(), 1);
        assert_eq!(storage.load().unwrap().total_xp, 0);
        assert_eq!(fs::read(&legacy).unwrap(), before);
    }

    /// A broken but small legacy file is copied, then fails to parse from the
    /// new location, where the normal quarantine path applies.
    #[test]
    fn test_malformed_legacy_profile_fails_to_parse_and_can_start_fresh() {
        let root = TempDir::new().unwrap();
        let data_dir = moved_data_dir(root.path());
        let legacy = legacy_profile_path(root.path());
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, "{garbage").unwrap();
        let storage = ProfileStorage::in_data_dir(&data_dir);

        assert!(storage.load().is_err());
        assert_eq!(fs::read_to_string(storage.path()).unwrap(), "{garbage");
        let backup = backed_up_path(storage.quarantine());
        assert_eq!(fs::read_to_string(backup).unwrap(), "{garbage");

        storage.start_fresh().unwrap();
        assert_eq!(storage.load().unwrap().level(), 1);
        assert_eq!(fs::read_to_string(&legacy).unwrap(), "{garbage");
    }

    #[test]
    fn test_quarantine_fails_without_a_regular_file() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path().join("missing.json"));
        assert_matches!(storage.quarantine(), QuarantineOutcome::Failed(_));

        let dir_storage = ProfileStorage::with_path(temp_dir.path());
        assert_matches!(dir_storage.quarantine(), QuarantineOutcome::Failed(_));
    }

    #[test]
    fn test_load_unreadable_path_is_error_not_new_profile() {
        let temp_dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(temp_dir.path());
        assert!(storage.load().is_err());
    }

    /// #441: a symlink to a device must be rejected, not read without bound.
    #[cfg(unix)]
    #[test]
    fn test_load_symlink_to_dev_zero_is_rejected() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("profile.json");
        std::os::unix::fs::symlink("/dev/zero", &path).unwrap();

        let err = ProfileStorage::with_path(&path).load().unwrap_err();

        assert_matches!(
            err,
            StorageError::Read {
                source: crate::security::CappedReadError::NotRegularFile,
                ..
            },
            "{err}"
        );
    }

    /// #441: a FIFO must be rejected without blocking.
    #[cfg(unix)]
    #[test]
    fn test_load_fifo_is_rejected_without_blocking() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("profile.json");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );

        assert!(ProfileStorage::with_path(&path).load().is_err());
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// #444: fresh data directory is 0700; profile and lock files are 0600.
    #[cfg(unix)]
    #[test]
    fn test_save_creates_private_directory_and_files() {
        let temp_dir = TempDir::new().unwrap();
        let dir = temp_dir.path().join("data");
        let path = dir.join("profile.json");

        ProfileStorage::with_path(&path)
            .save(&UserProfile::new())
            .unwrap();
        let storage = ProfileStorage::with_path(&path);
        assert_eq!(storage.acquire_instance_lock(), LockStatus::Acquired);

        assert_eq!(mode_of(&dir), 0o700);
        assert_eq!(mode_of(&path), 0o600);
        assert_eq!(mode_of(&dir.join("profile.json.lock")), 0o600);
    }

    /// #444 / FR-021: an existing world-readable profile is tightened on save.
    #[cfg(unix)]
    #[test]
    fn test_save_tightens_existing_broad_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("profile.json");
        fs::write(&path, "x").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        ProfileStorage::with_path(&path)
            .save(&UserProfile::new())
            .unwrap();

        assert_eq!(mode_of(&path), 0o600);
    }

    #[test]
    fn start_fresh_without_a_profile_file_is_a_no_backup_error() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));

        let err = storage.start_fresh().unwrap_err();

        assert_matches!(err, StorageError::NoBackup { .. }, "{err}");
        let chain = crate::security::error_chain(&err);
        assert_eq!(chain.matches("no profile file").count(), 1, "{chain}");
        assert!(!storage.exists());
    }

    #[test]
    fn delete_failure_is_a_typed_delete_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        fs::create_dir(&path).unwrap();

        let err = ProfileStorage::with_path(&path).delete().unwrap_err();

        assert_matches!(err, StorageError::Delete { .. }, "{err}");
    }

    #[test]
    fn quarantine_failure_for_a_missing_file_is_typed() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));

        std::assert_matches!(
            storage.quarantine(),
            QuarantineOutcome::Failed(e) if matches!(*e, QuarantineError::Missing)
        );
    }

    fn profile_with_xp(xp: u64) -> UserProfile {
        let mut profile = UserProfile::new();
        profile.add_xp(xp);
        profile
    }

    fn previous_bytes(storage: &ProfileStorage) -> Vec<u8> {
        fs::read(storage.path().with_added_extension("prev")).unwrap()
    }

    fn previous_exists(storage: &ProfileStorage) -> bool {
        storage.path().with_added_extension("prev").exists()
    }

    #[test]
    fn first_save_without_a_loaded_profile_makes_no_previous_copy() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));

        storage.save(&profile_with_xp(10)).unwrap();

        assert!(!previous_exists(&storage));
    }

    #[test]
    fn each_save_keeps_the_previous_one_as_prev() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));

        storage.save(&profile_with_xp(10)).unwrap();
        let first = fs::read(storage.path()).unwrap();
        storage.save(&profile_with_xp(20)).unwrap();

        assert_eq!(previous_bytes(&storage), first);
    }

    #[test]
    fn first_save_after_a_load_keeps_the_loaded_bytes() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("profile.json");
        ProfileStorage::with_path(&path)
            .save(&profile_with_xp(10))
            .unwrap();
        let loaded = fs::read(&path).unwrap();

        let storage = ProfileStorage::with_path(&path);
        let profile = storage.load().unwrap();
        storage.save(&profile).unwrap();

        assert_eq!(previous_bytes(&storage), loaded);
    }

    /// FR-121: bytes are never rotated from disk, so corruption of `profile.json` while the
    /// app runs cannot overwrite the last good copy.
    #[test]
    fn external_corruption_between_saves_leaves_prev_intact() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(10)).unwrap();
        let good = fs::read(storage.path()).unwrap();

        fs::write(storage.path(), "{corrupted while running").unwrap();
        storage.save(&profile_with_xp(20)).unwrap();

        assert_eq!(previous_bytes(&storage), good);
        assert_eq!(storage.load().unwrap().total_xp, 20);
    }

    #[test]
    fn start_fresh_does_not_rotate_the_corrupt_file_into_prev() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        fs::write(storage.path(), "{broken").unwrap();
        assert!(storage.load().is_err());

        storage.start_fresh().unwrap();

        assert!(!previous_exists(&storage));
    }

    #[test]
    fn clones_share_the_last_valid_bytes() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        let clone = storage.clone();

        storage.save(&profile_with_xp(10)).unwrap();
        let first = fs::read(storage.path()).unwrap();
        clone.save(&profile_with_xp(20)).unwrap();

        assert_eq!(previous_bytes(&storage), first);
    }

    #[test]
    fn debug_output_never_contains_profile_contents() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(424_242)).unwrap();

        let debug = format!("{storage:?}");

        assert!(!debug.contains("424242"), "{debug}");
        assert!(debug.contains("last_valid_bytes"), "{debug}");
    }

    #[test]
    fn a_poisoned_lock_does_not_stop_saving() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(10)).unwrap();
        let shared = std::sync::Arc::clone(&storage.last_valid);
        let _ = std::thread::spawn(move || {
            let _guard = shared.lock().unwrap();
            panic!("poison the lock");
        })
        .join();
        assert!(storage.last_valid.is_poisoned());

        storage.save(&profile_with_xp(20)).unwrap();

        assert_eq!(storage.load().unwrap().total_xp, 20);
    }

    #[test]
    fn a_failed_rotation_does_not_block_the_save() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(10)).unwrap();
        fs::create_dir(storage.path().with_added_extension("prev")).unwrap();

        storage.save(&profile_with_xp(20)).unwrap();

        assert_eq!(storage.load().unwrap().total_xp, 20);
    }

    #[test]
    fn delete_removes_the_previous_copy_too() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(10)).unwrap();
        storage.save(&profile_with_xp(20)).unwrap();
        assert!(previous_exists(&storage));

        storage.delete().unwrap();

        assert!(!previous_exists(&storage));
        assert!(!storage.exists());
    }

    #[test]
    fn delete_survives_an_unremovable_companion_file() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(10)).unwrap();
        let previous = storage.path().with_added_extension("prev");
        fs::create_dir(&previous).unwrap();

        storage.delete().unwrap();

        assert!(!storage.exists());
        assert!(previous.is_dir(), "the unremovable entry is left alone");
    }

    #[test]
    fn previous_copy_reports_only_a_loadable_prev() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        assert_eq!(storage.previous_copy(), PreviousCopy::Unavailable);

        storage.save(&profile_with_xp(10)).unwrap();
        storage.save(&profile_with_xp(20)).unwrap();
        assert_eq!(storage.previous_copy(), PreviousCopy::Available);

        fs::write(storage.path().with_added_extension("prev"), "{bad").unwrap();
        assert_eq!(storage.previous_copy(), PreviousCopy::Unavailable);
    }

    #[test]
    fn restore_previous_writes_the_validated_bytes_and_keeps_the_backup() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(10)).unwrap();
        storage.save(&profile_with_xp(20)).unwrap();
        let previous = previous_bytes(&storage);
        fs::write(storage.path(), "{broken").unwrap();

        let restored = storage.restore_previous().unwrap();

        assert_eq!(restored.total_xp, 10);
        assert_eq!(fs::read(storage.path()).unwrap(), previous);
        assert_eq!(backups_in(dir.path()).len(), 1);
    }

    #[test]
    fn restore_previous_refuses_a_prev_corrupted_after_the_offer() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(10)).unwrap();
        storage.save(&profile_with_xp(20)).unwrap();
        fs::write(storage.path(), "{broken").unwrap();
        assert_eq!(storage.previous_copy(), PreviousCopy::Available);

        fs::write(storage.path().with_added_extension("prev"), "{rotten").unwrap();
        let err = storage.restore_previous().unwrap_err();

        assert_matches!(err, StorageError::Corrupt { .. }, "{err}");
        assert_eq!(fs::read_to_string(storage.path()).unwrap(), "{broken");
    }

    #[test]
    fn restore_previous_without_a_backup_is_refused() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));

        let err = storage.restore_previous().unwrap_err();

        assert_matches!(err, StorageError::NoBackup { .. }, "{err}");
    }

    #[test]
    fn restore_previous_without_a_prev_file_is_a_read_error() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        fs::write(storage.path(), "{broken").unwrap();

        let err = storage.restore_previous().unwrap_err();

        assert_matches!(err, StorageError::Read { .. }, "{err}");
        assert_eq!(fs::read_to_string(storage.path()).unwrap(), "{broken");
    }

    #[test]
    fn start_fresh_replaces_the_restorable_prev_on_the_next_save() {
        let dir = TempDir::new().unwrap();
        let storage = ProfileStorage::with_path(dir.path().join("profile.json"));
        storage.save(&profile_with_xp(10)).unwrap();
        storage.save(&profile_with_xp(20)).unwrap();
        let old_prev = previous_bytes(&storage);
        fs::write(storage.path(), "{broken").unwrap();
        assert!(storage.load().is_err());

        storage.start_fresh().unwrap();
        assert_eq!(previous_bytes(&storage), old_prev, "still restorable");
        storage.save(&profile_with_xp(30)).unwrap();

        assert_ne!(previous_bytes(&storage), old_prev);
    }
}
