//! Pure-Rust filesystem watcher for Floret's data directory.
//!
//! Monitors a data directory recursively via [`notify::RecommendedWatcher`],
//! filters events down to tracked note/metadata/category files, and debounces
//! bursts into coalesced [`WatchEvent::DataChanged`] notifications that the
//! app's platform event pump can poll without blocking. [`Changes`] says which
//! files they are about.
//!
//! Tracked paths (relative to the watched data directory):
//! - `notes/<name>.md` (non-hidden, direct children of `notes/`)
//! - `meta/<name>.json` (non-hidden, direct children of `meta/`)
//! - `boards/<name>.json` (non-hidden, direct children of `boards/`)
//! - `categories.json` and `tile_groups.json` at the root
//!
//! Creating, removing or renaming `notes/`, `meta/` or `boards/` itself also
//! counts, so swapping a whole directory in (restoring a backup) is noticed. So
//! does anything that appears in `deleted/`: the trash of the system puts notes
//! back there.
//!
//! Lock files (`.floret.lock`), migration markers (`.floret-moved`), first-run
//! markers (`.seeded`), atomic-write temp files (`*.tmp`, `.floret-*`),
//! images (`images/*`), hidden dot-files, and nested subdirectories are ignored.
//!
//! An OS watch follows a directory object, not a path, and dies with it. The
//! worker thread therefore checks that the data directory is still the one
//! being watched, re-establishes the watch when it is not (waiting for the
//! directory to reappear if necessary) and then reports one change.

use std::collections::HashSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, TrySendError};
use std::sync::nonpoison::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::event::{EventKind, MetadataKind, ModifyKind};
use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::{PlatformError, Result};

/// Default quiet period after the last relevant filesystem event before
/// emitting [`WatchEvent::DataChanged`].
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(250);

/// Longest a [`WatchEvent::DataChanged`] is held back by continuing activity.
/// Without a bound, a long sync that writes more often than the debounce would
/// postpone the reload until it finishes.
pub const DEFAULT_MAX_WAIT: Duration = Duration::from_secs(2);

/// How often the data directory is checked to still be the watched one. Not
/// every replacement produces an event, e.g. renaming an ancestor.
const HEALTH_CHECK_INTERVAL: Duration = Duration::from_secs(1);
/// First delay before re-establishing a lost watch; doubled after each
/// failure up to [`MAX_RETRY_DELAY`].
const INITIAL_RETRY_DELAY: Duration = Duration::from_millis(100);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(5);
/// A watch that lasted this long resets the retry delay. One lost sooner keeps
/// backing off, so a persistently failing backend cannot spin.
const STABLE_WATCH: Duration = Duration::from_secs(10);

/// A coalesced filesystem notification for the watched data directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEvent {
    /// One or more tracked files (`notes/*.md`, `meta/*.json`, `boards/*.json`,
    /// `categories.json` or `tile_groups.json`) were created, modified, renamed,
    /// or removed.
    DataChanged,
}

/// What has changed in the watched data directory.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Changes {
    /// The tracked files that the system has named.
    pub files: HashSet<PathBuf>,
    /// Whether any other file may have changed as well: the system has lost count,
    /// or a whole directory is another one now.
    pub is_incomplete: bool,
}

impl Changes {
    fn add(&mut self, other: Self) {
        self.files.extend(other.files);
        self.is_incomplete |= other.is_incomplete;
    }
}

/// Configuration for [`DataDirWatcher`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WatchConfig {
    /// Quiet period after the last relevant filesystem event before emitting
    /// [`WatchEvent::DataChanged`]. Continuing activity cannot postpone it
    /// beyond [`DEFAULT_MAX_WAIT`].
    pub debounce: Duration = DEFAULT_DEBOUNCE,
}

/// Internal signal sent to the debounce worker thread.
enum Signal {
    Activity,
    /// The OS watch of this generation no longer observes the directory.
    /// The generation lets reports from an already replaced watch be ignored.
    Lost {
        generation: u64,
    },
    Stop,
}

/// Watches a Floret data directory and emits debounced [`WatchEvent`]s.
///
/// Dropping the watcher signals the debounce thread to stop, tears down the
/// underlying OS watcher, and joins the worker thread before returning.
pub struct DataDirWatcher {
    watched_dir: PathBuf,
    debounce: Duration,
    events: mpsc::Receiver<WatchEvent>,
    /// Everything since the last [`Self::drain`]. A change is here before the
    /// event that tells about it.
    changes: Arc<Mutex<Changes>>,
    stop_tx: Option<mpsc::Sender<Signal>>,
    worker: Option<JoinHandle<()>>,
}

impl fmt::Debug for DataDirWatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataDirWatcher")
            .field("watched_dir", &self.watched_dir)
            .field("debounce", &self.debounce)
            .finish_non_exhaustive()
    }
}

impl DataDirWatcher {
    /// Starts watching `dir` with the default [`WatchConfig`] (250ms debounce).
    pub fn watch(dir: &Path) -> Result<Self> {
        Self::with_config(dir, WatchConfig::default())
    }

    /// Starts watching `dir` recursively with the given trailing-edge
    /// `debounce` duration.
    pub fn new(dir: &Path, debounce: Duration) -> Result<Self> {
        Self::with_config(dir, WatchConfig { debounce })
    }

    /// Starts watching `dir` recursively using `config`.
    pub fn with_config(dir: &Path, config: WatchConfig) -> Result<Self> {
        let metadata = std::fs::metadata(dir)?;
        if !metadata.is_dir() {
            return Err(PlatformError::InvalidArgument {
                what: "data directory",
                value: dir.display().to_string(),
                reason: "path is not a directory",
            });
        }

        let watched_dir = dir.to_path_buf();
        let (signal_tx, signal_rx) = mpsc::channel::<Signal>();
        // Capacity 1 deduplicates unread `DataChanged` notifications so an
        // unpolled consumer never accumulates an unbounded backlog.
        let (out_tx, out_rx) = mpsc::sync_channel::<WatchEvent>(1);

        let changes = Arc::default();
        // Established here rather than on the worker so that failures reach
        // the caller.
        let reports = Reports {
            signals: signal_tx.clone(),
            changes: Arc::clone(&changes),
        };
        let mut supervisor = Supervisor::new(watched_dir.clone(), reports)?;

        let debounce = config.debounce;
        let worker = thread::Builder::new()
            .name("floret-watcher".to_owned())
            .spawn(move || {
                debounce_loop(
                    &signal_rx,
                    &out_tx,
                    debounce,
                    DEFAULT_MAX_WAIT,
                    Some(&mut supervisor),
                );
            })?;

        tracing::debug!(
            dir = %watched_dir.display(),
            ?debounce,
            "started data directory watcher"
        );

        Ok(Self {
            watched_dir,
            debounce,
            events: out_rx,
            changes,
            stop_tx: Some(signal_tx),
            worker: Some(worker),
        })
    }

    /// Directory path passed when constructing this watcher.
    pub fn watched_dir(&self) -> &Path {
        &self.watched_dir
    }

    /// Returns the next pending debounced event without blocking.
    pub fn try_recv(&self) -> Option<WatchEvent> {
        self.events.try_recv().ok()
    }

    /// Drains all pending events and returns what has changed if at least one
    /// [`WatchEvent::DataChanged`] arrived since the last poll.
    pub fn drain(&self) -> Option<Changes> {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            match event {
                WatchEvent::DataChanged => changed = true,
            }
        }
        changed.then(|| std::mem::take(&mut *self.changes.lock()))
    }
}

impl Drop for DataDirWatcher {
    fn drop(&mut self) {
        // Wakes the worker so shutdown does not wait for a pending timer. The
        // worker owns the OS watcher and tears it down on exit.
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(Signal::Stop);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Installs a recursive watch, retrying macOS FSEvents' transient
/// `WatchStartFailed` error with short exponential backoff.
fn watch_recursive_with_retry(watcher: &mut RecommendedWatcher, path: &Path) -> Result<()> {
    const MAX_RETRIES: usize = 5;
    const BASE_DELAY: Duration = Duration::from_millis(25);

    for attempt in 0..=MAX_RETRIES {
        match watcher.watch(path, RecursiveMode::Recursive) {
            Ok(()) => return Ok(()),
            Err(err)
                if matches!(err.kind, notify::ErrorKind::WatchStartFailed)
                    && attempt < MAX_RETRIES =>
            {
                tracing::debug!(
                    path = %path.display(),
                    attempt,
                    "filesystem watch start failed transiently; retrying"
                );
                let _ = watcher.unwatch(path);
                thread::sleep(BASE_DELAY * (1u32 << attempt));
            }
            Err(err) => return Err(err.into()),
        }
    }
    unreachable!("retry loop always returns on final attempt")
}

/// Where a watch tells what it sees.
#[derive(Clone)]
struct Reports {
    signals: mpsc::Sender<Signal>,
    changes: Arc<Mutex<Changes>>,
}

impl Reports {
    fn changed(&self, changes: Changes) {
        self.changes.lock().add(changes);
        let _ = self.signals.send(Signal::Activity);
    }

    fn lost(&self, generation: u64) {
        let _ = self.signals.send(Signal::Lost { generation });
    }
}

/// Starts a recursive watch on `dir`.
fn start_watch(dir: &Path, reports: &Reports, generation: u64) -> Result<RecommendedWatcher> {
    let canonical_root = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let raw_root = dir.to_path_buf();
    let cb_canonical = canonical_root.clone();
    let reports = reports.clone();
    // Request only create/remove/modify events so Linux inotify does not
    // wake up on read-only opens/closes when Floret itself reloads notes.
    let notify_config = Config::default().with_event_kinds(EventKindMask::CORE);
    let mut watcher = RecommendedWatcher::new(
        move |result: notify::Result<notify::Event>| match result {
            Ok(event) => {
                if is_root_lost_event(&cb_canonical, &raw_root, &event) {
                    tracing::debug!(kind = ?event.kind, "data directory removed or renamed");
                    reports.lost(generation);
                } else if let Some(changes) = changes_in(&cb_canonical, &raw_root, &event) {
                    tracing::trace!(
                        kind = ?event.kind,
                        paths = ?event.paths,
                        rescan = event.need_rescan(),
                        "relevant data directory event"
                    );
                    reports.changed(changes);
                }
            }
            Err(error) => {
                tracing::warn!(%error, "filesystem watcher reported an error");
                if is_fatal_error(&cb_canonical, &raw_root, &error) {
                    reports.lost(generation);
                }
            }
        },
        notify_config,
    )?;
    watch_recursive_with_retry(&mut watcher, &canonical_root)?;
    Ok(watcher)
}

/// Keeps an OS watch on the data directory alive across its removal or
/// replacement. Driven by the worker thread.
struct Supervisor {
    dir: PathBuf,
    reports: Reports,
    /// `None` while the watch is lost.
    watcher: Option<RecommendedWatcher>,
    /// The directory `watcher` was started on.
    identity: Option<DirIdentity>,
    generation: u64,
    established_at: Instant,
    retry_delay: Duration,
    /// Next health check, or next attempt while the watch is lost.
    due: Instant,
}

impl Supervisor {
    fn new(dir: PathBuf, reports: Reports) -> Result<Self> {
        // Read before watching: a swap in between then shows up as a mismatch.
        let identity = directory_identity(&dir);
        let watcher = start_watch(&dir, &reports, 0)?;
        let now = Instant::now();
        Ok(Self {
            dir,
            reports,
            watcher: Some(watcher),
            identity,
            generation: 0,
            established_at: now,
            retry_delay: INITIAL_RETRY_DELAY,
            due: now + HEALTH_CHECK_INTERVAL,
        })
    }

    /// Discards the watch and schedules its replacement.
    fn lose(&mut self) {
        tracing::warn!(dir = %self.dir.display(), "lost the data directory watch; re-establishing");
        self.watcher = None;
        if self.established_at.elapsed() >= STABLE_WATCH {
            self.retry_delay = INITIAL_RETRY_DELAY;
        }
        self.schedule_retry();
    }

    fn schedule_retry(&mut self) {
        self.due = Instant::now() + self.retry_delay;
        self.retry_delay = (self.retry_delay * 2).min(MAX_RETRY_DELAY);
    }

    fn report_lost(&mut self, generation: u64) {
        if self.watcher.is_some() && generation == self.generation {
            self.lose();
        }
    }

    /// Runs the work that is due. Returns `true` if the watch was just
    /// re-established, in which case anything may have changed meanwhile.
    fn tick(&mut self) -> bool {
        if Instant::now() < self.due {
            return false;
        }
        let identity = directory_identity(&self.dir);
        if self.watcher.is_some() {
            if identity.is_some() && identity == self.identity {
                self.due = Instant::now() + HEALTH_CHECK_INTERVAL;
            } else {
                self.lose();
            }
            return false;
        }
        if identity.is_none() {
            self.schedule_retry();
            return false;
        }
        self.generation += 1;
        match start_watch(&self.dir, &self.reports, self.generation) {
            Ok(watcher) => {
                tracing::info!(dir = %self.dir.display(), "re-established the data directory watch");
                self.reports.changes.lock().is_incomplete = true;
                self.watcher = Some(watcher);
                self.identity = identity;
                self.established_at = Instant::now();
                self.due = self.established_at + HEALTH_CHECK_INTERVAL;
                true
            }
            Err(error) => {
                tracing::debug!(%error, "could not re-establish the data directory watch");
                self.schedule_retry();
                false
            }
        }
    }
}

/// Identifies a directory object independently of its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirIdentity {
    volume: u64,
    index: u64,
}

/// `None` if `path` is not a reachable directory.
#[cfg(unix)]
fn directory_identity(path: &Path) -> Option<DirIdentity> {
    use std::os::unix::fs::MetadataExt as _;

    let metadata = std::fs::metadata(path).ok()?;
    metadata.is_dir().then(|| DirIdentity {
        volume: metadata.dev(),
        index: metadata.ino(),
    })
}

/// `None` if `path` is not a reachable directory. Creation times would not do:
/// NTFS "tunneling" hands a recreated name its predecessor's creation time.
#[cfg(windows)]
fn directory_identity(path: &Path) -> Option<DirIdentity> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::os::windows::io::AsRawHandle as _;

    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
        GetFileInformationByHandle,
    };

    // No access rights are needed to query identity; backup semantics is what
    // allows opening a directory at all.
    let directory = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .ok()?;
    // SAFETY: a plain C struct of integers, for which all zeroes is valid.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open for the duration of the call and `info` is a
    // valid out-pointer.
    if unsafe { GetFileInformationByHandle(directory.as_raw_handle(), &raw mut info) } == 0 {
        return None;
    }
    (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0).then(|| DirIdentity {
        volume: u64::from(info.dwVolumeSerialNumber),
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    })
}

/// Trailing-edge debounce worker loop. A burst fires once it has been quiet
/// for `debounce`, or `max_wait` after it began, whichever comes first. The
/// loop also runs `supervisor`'s timers, so no second thread is needed.
fn debounce_loop(
    signal_rx: &mpsc::Receiver<Signal>,
    out_tx: &mpsc::SyncSender<WatchEvent>,
    debounce: Duration,
    max_wait: Duration,
    mut supervisor: Option<&mut Supervisor>,
) {
    // When the pending burst began, and when it is due.
    let mut burst: Option<(Instant, Instant)> = None;

    loop {
        let wake_at = burst
            .map(|(_, fire_at)| fire_at)
            .into_iter()
            .chain(supervisor.as_ref().map(|supervisor| supervisor.due))
            .min();
        let signal = match wake_at {
            Some(at) => signal_rx.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => signal_rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match signal {
            Ok(Signal::Activity) => {
                if debounce.is_zero() {
                    if !emit_change(out_tx) {
                        break;
                    }
                } else {
                    let now = Instant::now();
                    let started = burst.map_or(now, |(started, _)| started);
                    burst = Some((started, (now + debounce).min(started + max_wait)));
                }
            }
            Ok(Signal::Lost { generation }) => {
                if let Some(supervisor) = supervisor.as_mut() {
                    supervisor.report_lost(generation);
                }
            }
            Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }

        // Checked after every signal, not only on timeout: a steady stream of
        // signals must not starve either timer.
        if burst.is_some_and(|(_, fire_at)| Instant::now() >= fire_at) {
            burst = None;
            if !emit_change(out_tx) {
                break;
            }
        }
        if supervisor
            .as_mut()
            .is_some_and(|supervisor| supervisor.tick())
            && !emit_change(out_tx)
        {
            break;
        }
    }
}

/// Emits a coalesced [`WatchEvent::DataChanged`], returning `false` if the
/// receiver has been dropped.
fn emit_change(out_tx: &mpsc::SyncSender<WatchEvent>) -> bool {
    match out_tx.try_send(WatchEvent::DataChanged) {
        Ok(()) | Err(TrySendError::Full(_)) => true,
        Err(TrySendError::Disconnected(_)) => false,
    }
}

/// What has changed according to `event`, or `None` if Floret reads nothing of that.
fn changes_in(canonical_root: &Path, raw_root: &Path, event: &notify::Event) -> Option<Changes> {
    // Kernel/backend overflow notices may carry no paths; always trigger a
    // reload so bulk external changes are never silently missed.
    if event.need_rescan() {
        return Some(Changes {
            is_incomplete: true,
            ..Changes::default()
        });
    }
    if !is_relevant_event_kind(event.kind) {
        return None;
    }
    let under_root = |path: &Path, is: fn(&Path, &Path) -> bool| {
        [canonical_root, raw_root]
            .into_iter()
            .any(|root| is(root, path))
    };
    let named = event.paths.iter();
    let files: HashSet<PathBuf> = named
        .filter(|path| under_root(path, is_relevant_path))
        .cloned()
        .collect();
    let entries = if is_entry_change(event.kind) {
        event.paths.as_slice()
    } else {
        &[]
    };
    let is_incomplete = entries.iter().any(|path| under_root(path, is_tracked_dir));
    // A note from the trash is not where it belongs yet. When it is, that is a change
    // of its own.
    let is_restored = entries.iter().any(|path| under_root(path, is_restored));
    (is_incomplete || is_restored || !files.is_empty()).then_some(Changes {
        files,
        is_incomplete,
    })
}

/// Whether `kind` adds, removes or renames a directory entry. A plain
/// directory `Modify` must not count: Floret's own temp files cause those.
fn is_entry_change(kind: EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
    )
}

/// Whether `event` says the watched directory itself was removed or renamed.
/// Checked in addition to its identity, because a filesystem may hand a
/// recreated directory the inode of the one just deleted.
fn is_root_lost_event(canonical_root: &Path, raw_root: &Path, event: &notify::Event) -> bool {
    matches!(
        event.kind,
        EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
    ) && event.paths.iter().any(|path| {
        [canonical_root, raw_root]
            .into_iter()
            .any(|root| matches_under(root, path, |segments| segments.is_empty()))
    })
}

/// Whether a backend error leaves part of the tracked tree unobserved: one
/// that names no path, or the root, `notes/` or `meta/`.
fn is_fatal_error(canonical_root: &Path, raw_root: &Path, error: &notify::Error) -> bool {
    // Starting over would hit the same limit and lose the watches that did fit.
    if matches!(error.kind, notify::ErrorKind::MaxFilesWatch) {
        return false;
    }
    error.paths.is_empty()
        || error.paths.iter().any(|path| {
            [canonical_root, raw_root].into_iter().any(|root| {
                matches_under(root, path, |segments| segments.is_empty())
                    || is_tracked_dir(root, path)
            })
        })
}

/// Whether `path` is exactly `<root>/notes`, `<root>/meta` or `<root>/boards`.
fn is_tracked_dir(root: &Path, path: &Path) -> bool {
    matches_under(root, path, |segments| {
        matches!(segments, ["notes" | "meta" | "boards"])
    })
}

/// Whether `path` is where a note from the trash of the system comes back to.
/// `<root>/deleted` itself counts, too: what is put into a folder that is new may be there
/// before that is watched.
fn is_restored(root: &Path, path: &Path) -> bool {
    matches_under(root, path, |segments| {
        matches!(segments, ["deleted"] | ["deleted", _])
    })
}

fn is_relevant_event_kind(kind: EventKind) -> bool {
    match kind {
        EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime))
        | EventKind::Access(_)
        | EventKind::Other => false,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any => true,
    }
}

/// Returns whether `path` refers to a tracked Floret data file under `root`:
/// - `notes/<name>.md` (non-hidden, no nested subdirectories)
/// - `meta/<name>.json` (non-hidden, no nested subdirectories)
/// - `boards/<name>.json` (non-hidden, no nested subdirectories)
/// - `categories.json` and `tile_groups.json` at `root`
///
/// Everything else (`.floret.lock`, `.floret-moved`, `.seeded`, `*.tmp`,
/// `images/*`, hidden dot-files, subdirectories, and unrelated paths) returns
/// `false`.
pub(crate) fn is_relevant_path(root: &Path, path: &Path) -> bool {
    matches_under(root, path, is_relevant_relative_segments)
}

/// Whether `path` lies at or under `root` and `accept` approves the segments
/// that remain after it.
fn matches_under(root: &Path, path: &Path, accept: impl Fn(&[&str]) -> bool) -> bool {
    // Fast path: native OS component-wise prefix match (preserves support for
    // non-UTF-8 ancestor directory names with zero heap allocation).
    if let Ok(relative) = path.strip_prefix(root) {
        return matches_relative_path(relative, accept);
    }

    // Fallback: handle cross-platform canonicalization and prefix quirks
    // (`\\?\` / `\\?\UNC\` verbatim prefixes, drive-letter casing, mixed path
    // separators, and macOS `/private/{var,tmp,etc}` symlink prefixes).
    let (Some(root_str), Some(path_str)) = (root.to_str(), path.to_str()) else {
        return false;
    };
    let root_norm = NormalizedPath::parse(root_str);
    let path_norm = NormalizedPath::parse(path_str);
    let Some(relative_segments) = path_norm.strip_prefix(&root_norm) else {
        return false;
    };
    if relative_segments.contains(&"..") {
        return false;
    }
    accept(relative_segments)
}

fn matches_relative_path(relative: &Path, accept: impl Fn(&[&str]) -> bool) -> bool {
    let mut segments = [""; 2];
    let mut len = 0;

    for component in relative.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => {
                if len >= segments.len() {
                    return false;
                }
                let Some(part) = part.to_str() else {
                    return false;
                };
                segments[len] = part;
                len += 1;
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }

    accept(&segments[..len])
}

fn is_relevant_relative_segments(segments: &[&str]) -> bool {
    match segments {
        ["categories.json" | "tile_groups.json"] => true,
        ["notes", name] => is_tracked_file(name, ".md"),
        ["meta" | "boards", name] => is_tracked_file(name, ".json"),
        _ => false,
    }
}

fn is_tracked_file(name: &str, expected_suffix: &str) -> bool {
    if name.starts_with('.') {
        return false;
    }
    name.strip_suffix(expected_suffix)
        .is_some_and(|stem| !stem.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RootKind {
    UnixAbs,
    WindowsDrive(u8),
    WindowsUnc,
    Relative,
}

struct NormalizedPath<'a> {
    kind: RootKind,
    segments: Vec<&'a str>,
}

impl<'a> NormalizedPath<'a> {
    fn parse(raw: &'a str) -> Self {
        let (kind, rest) = if let Some(rest) = raw
            .strip_prefix(r"\\?\UNC\")
            .or_else(|| raw.strip_prefix(r"\\?\unc\"))
        {
            (RootKind::WindowsUnc, rest)
        } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
            parse_drive_or_relative(rest)
        } else if let Some(rest) = raw.strip_prefix(r"\\") {
            (RootKind::WindowsUnc, rest)
        } else if let Some(rest) = raw.strip_prefix('/') {
            (RootKind::UnixAbs, rest)
        } else {
            parse_drive_or_relative(raw)
        };

        let segments = rest
            .split(['/', '\\'])
            .filter(|seg| !seg.is_empty() && *seg != ".")
            .collect();

        Self { kind, segments }
    }

    fn strip_prefix(&self, root: &Self) -> Option<&[&'a str]> {
        if self.kind != root.kind {
            return None;
        }
        let case_insensitive =
            matches!(self.kind, RootKind::WindowsDrive(_) | RootKind::WindowsUnc);

        if let Some(tail) = strip_segments(&self.segments, &root.segments, case_insensitive) {
            return Some(tail);
        }

        // macOS symlinks `/var`, `/tmp`, and `/etc` to `/private/{var,tmp,etc}`.
        // FSEvents may report the canonical spelling while callers pass the
        // symlinked path (or vice versa).
        if self.kind == RootKind::UnixAbs {
            let self_unprefixed = strip_macos_private(&self.segments);
            let root_unprefixed = strip_macos_private(&root.segments);
            return strip_segments(self_unprefixed, root_unprefixed, false);
        }

        None
    }
}

fn parse_drive_or_relative(raw: &str) -> (RootKind, &str) {
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let rest = &raw[2..];
        if rest.is_empty() || rest.starts_with('\\') || rest.starts_with('/') {
            return (RootKind::WindowsDrive(bytes[0].to_ascii_uppercase()), rest);
        }
    }
    (RootKind::Relative, raw)
}

fn strip_macos_private<'a, 'b>(segments: &'b [&'a str]) -> &'b [&'a str] {
    match segments {
        ["private", "var" | "tmp" | "etc", ..] => &segments[1..],
        _ => segments,
    }
}

fn strip_segments<'a, 'b>(
    path: &'b [&'a str],
    prefix: &[&str],
    case_insensitive: bool,
) -> Option<&'b [&'a str]> {
    if path.len() < prefix.len() {
        return None;
    }
    let matches = path.iter().zip(prefix.iter()).all(|(a, b)| {
        if case_insensitive {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    });
    matches.then(|| &path[prefix.len()..])
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use notify::event::{
        AccessKind, AccessMode, CreateKind, DataChange, Flag, RemoveKind, RenameMode,
    };

    use super::*;

    fn spawn_loop(
        debounce: Duration,
        max_wait: Duration,
    ) -> (
        mpsc::Sender<Signal>,
        mpsc::Receiver<WatchEvent>,
        JoinHandle<()>,
    ) {
        let (sig_tx, sig_rx) = mpsc::channel();
        let (out_tx, out_rx) = mpsc::sync_channel(1);
        let handle = thread::spawn(move || {
            debounce_loop(&sig_rx, &out_tx, debounce, max_wait, None);
        });
        (sig_tx, out_rx, handle)
    }

    #[test]
    fn default_watch_config_uses_250ms_debounce() {
        assert_eq!(WatchConfig::default().debounce, Duration::from_millis(250));
        assert_eq!(DEFAULT_DEBOUNCE, Duration::from_millis(250));
    }

    #[test]
    fn relevant_paths_match_unix_layout() {
        let root = Path::new("/home/alice/.local/share/floret");

        assert!(is_relevant_path(
            root,
            Path::new("/home/alice/.local/share/floret/notes/0196a1b2.md")
        ));
        assert!(is_relevant_path(
            root,
            Path::new("/home/alice/.local/share/floret/notes/welcome-note.md")
        ));
        assert!(is_relevant_path(
            root,
            Path::new("/home/alice/.local/share/floret/meta/0196a1b2.json")
        ));
        assert!(is_relevant_path(
            root,
            Path::new("/home/alice/.local/share/floret/categories.json")
        ));
        assert!(is_relevant_path(
            root,
            Path::new("/home/alice/.local/share/floret/tile_groups.json")
        ));
        assert!(is_relevant_path(
            root,
            Path::new("/home/alice/.local/share/floret/boards/0197.json")
        ));
        // Trailing slash on root and Unicode note names.
        assert!(is_relevant_path(
            Path::new("/home/alice/.local/share/floret/"),
            Path::new("/home/alice/.local/share/floret/notes/筆記-note.md")
        ));
    }

    #[test]
    fn relevant_paths_match_windows_layout_and_verbatim_prefixes() {
        let verbatim_root = Path::new(r"\\?\C:\Users\Alice\AppData\Roaming\floret");
        let plain_root = Path::new(r"C:\Users\Alice\AppData\Roaming\floret");
        let lower_drive_root = Path::new(r"c:\users\alice\appdata\roaming\floret");

        let candidates = [
            r"C:\Users\Alice\AppData\Roaming\floret\notes\abc.md",
            r"\\?\C:\Users\Alice\AppData\Roaming\floret\notes\abc.md",
            "c:/Users/Alice/AppData/Roaming/floret/meta/abc.json",
            r"C:\Users\Alice\AppData\Roaming\floret\categories.json",
        ];

        for root in [verbatim_root, plain_root, lower_drive_root] {
            for candidate in candidates {
                assert!(
                    is_relevant_path(root, Path::new(candidate)),
                    "expected relevant: root={root:?}, path={candidate:?}"
                );
            }
        }

        // UNC verbatim vs standard UNC prefix
        let unc_verbatim = Path::new(r"\\?\UNC\server\share\floret");
        let unc_plain = Path::new(r"\\server\share\floret");
        assert!(is_relevant_path(
            unc_verbatim,
            Path::new(r"\\server\share\floret\notes\abc.md")
        ));
        assert!(is_relevant_path(
            unc_plain,
            Path::new(r"\\?\UNC\server\share\floret\meta\abc.json")
        ));
    }

    #[test]
    fn relevant_paths_handle_macos_private_symlink_prefix() {
        let symlink_root = Path::new("/var/folders/ab/cd/T/.tmp123");
        let canonical_root = Path::new("/private/var/folders/ab/cd/T/.tmp123");

        assert!(is_relevant_path(
            symlink_root,
            Path::new("/private/var/folders/ab/cd/T/.tmp123/notes/abc.md")
        ));
        assert!(is_relevant_path(
            canonical_root,
            Path::new("/var/folders/ab/cd/T/.tmp123/meta/abc.json")
        ));
        assert!(is_relevant_path(
            Path::new("/tmp/floret"),
            Path::new("/private/tmp/floret/categories.json")
        ));
    }

    #[test]
    fn ignores_lock_markers_temp_images_hidden_nested_and_unrelated_paths() {
        let unix_root = Path::new("/data/floret");
        let unix_ignored = [
            "/data/floret",
            "/data/floret/notes",
            "/data/floret/meta",
            "/data/floret/images",
            "/data/floret/.floret.lock",
            "/data/floret/.floret-moved",
            "/data/floret/.seeded",
            "/data/floret/.DS_Store",
            "/data/floret/config.json",
            "/data/floret/categories.json.tmp",
            "/data/floret/tile_groups.json.corrupt",
            "/data/floret/.floret-tmp123.tmp",
            "/data/floret/boards/.floret-tmp123.tmp",
            "/data/floret/boards/abc.canvas",
            "/data/floret/notes/abc.md.tmp",
            "/data/floret/notes/.floret-abc123.tmp",
            "/data/floret/notes/.hidden.md",
            "/data/floret/notes/.md",
            "/data/floret/notes/abc.txt",
            "/data/floret/notes/abc.json",
            "/data/floret/notes/sub/abc.md",
            "/data/floret/notes/a/b/abc.md",
            "/data/floret/meta/abc.json.tmp",
            "/data/floret/meta/.floret-abc123.tmp",
            "/data/floret/meta/.hidden.json",
            "/data/floret/meta/.json",
            "/data/floret/meta/abc.md",
            "/data/floret/meta/sub/abc.json",
            "/data/floret/images/a.png",
            "/data/floret/images/not-a-note.md",
            "/data/floret/notes/../categories.json",
            "/data/floret/notes/../.floret.lock",
            "/data/floret-backup/notes/abc.md",
            "/other/floret/notes/abc.md",
            "notes/abc.md",
        ];

        for path in unix_ignored {
            assert!(
                !is_relevant_path(unix_root, Path::new(path)),
                "expected ignored: {path}"
            );
        }

        let win_root = Path::new(r"C:\Users\Alice\floret");
        let win_ignored = [
            r"C:\Users\Alice\floret\.floret.lock",
            r"C:\Users\Alice\floret\.floret-moved",
            r"C:\Users\Alice\floret\.seeded",
            r"C:\Users\Alice\floret\notes\abc.md.tmp",
            r"C:\Users\Alice\floret\notes\.floret-123.tmp",
            r"C:\Users\Alice\floret\notes\nested\abc.md",
            r"C:\Users\Alice\floret\meta\.hidden.json",
            r"C:\Users\Alice\floret\images\pic.png",
            r"D:\Users\Alice\floret\notes\abc.md",
            r"C:\Users\Alice\floret2\notes\abc.md",
            r"C:\Users\Alice\floret\notes\..\categories.json",
        ];

        for path in win_ignored {
            assert!(
                !is_relevant_path(win_root, Path::new(path)),
                "expected ignored: {path}"
            );
        }
    }

    #[test]
    fn event_filter_accepts_mutations_and_rescan_but_rejects_access_events() {
        let root = Path::new("/data/floret");
        let note_path = PathBuf::from("/data/floret/notes/abc.md");

        let accepted_kinds = [
            EventKind::Create(CreateKind::File),
            EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            EventKind::Modify(ModifyKind::Name(RenameMode::To)),
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::WriteTime)),
            EventKind::Remove(RemoveKind::File),
            EventKind::Any,
        ];
        for kind in accepted_kinds {
            let event = notify::Event::new(kind).add_path(note_path.clone());
            let named = Changes {
                files: HashSet::from([note_path.clone()]),
                is_incomplete: false,
            };
            assert_eq!(changes_in(root, root, &event), Some(named), "{kind:?}");
        }

        let ignored_kinds = [
            EventKind::Access(AccessKind::Read),
            EventKind::Access(AccessKind::Open(AccessMode::Read)),
            EventKind::Access(AccessKind::Close(AccessMode::Read)),
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime)),
            EventKind::Other,
        ];
        for kind in ignored_kinds {
            let event = notify::Event::new(kind).add_path(note_path.clone());
            assert_eq!(changes_in(root, root, &event), None, "ignored {kind:?}");
        }

        // Rescan events have no paths and must always trigger a reload.
        let rescan = notify::Event::new(EventKind::Other).set_flag(Flag::Rescan);
        let anything = Changes {
            files: HashSet::new(),
            is_incomplete: true,
        };
        assert_eq!(changes_in(root, root, &rescan), Some(anything));
    }

    #[test]
    fn a_rename_names_only_the_file_that_is_tracked() {
        let root = Path::new("/data/floret");
        let note = PathBuf::from("/data/floret/notes/abc.md");
        let event = notify::Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(PathBuf::from("/data/floret/notes/.floret-1.tmp"))
            .add_path(note.clone());
        let changes = changes_in(root, root, &event).expect("relevant");
        assert_eq!(changes.files, HashSet::from([note]));
        assert!(!changes.is_incomplete);
    }

    #[test]
    fn a_note_that_comes_back_from_the_trash_counts() {
        let root = Path::new("/data/floret");
        let counts = |kind: EventKind, path: &str| {
            let event = notify::Event::new(kind).add_path(PathBuf::from(path));
            let changes = changes_in(root, root, &event);
            // The other notes stay as they are.
            assert!(
                changes
                    .as_ref()
                    .is_none_or(|changes| *changes == Changes::default())
            );
            changes.is_some()
        };
        let created = EventKind::Create(CreateKind::Folder);
        assert!(counts(created, "/data/floret/deleted"));
        assert!(counts(created, "/data/floret/deleted/Milk"));
        assert!(!counts(created, "/data/floret/deleted/Milk/abc.md"));
        assert!(!counts(created, "/data/floret/other/Milk"));
        let modified = EventKind::Modify(ModifyKind::Data(DataChange::Content));
        assert!(!counts(modified, "/data/floret/deleted/Milk"));
    }

    #[test]
    fn debounce_loop_coalesces_burst_and_deduplicates_unread_events() {
        let (sig_tx, out_rx, handle) = spawn_loop(Duration::from_millis(40), DEFAULT_MAX_WAIT);

        // Rapid burst -> single event after quiet window. Without pauses: on a busy
        // machine, one of them can last longer than the window and end the burst.
        for _ in 0..10 {
            sig_tx.send(Signal::Activity).expect("send activity");
        }
        assert_eq!(
            out_rx.recv_timeout(Duration::from_secs(2)),
            Ok(WatchEvent::DataChanged)
        );
        thread::sleep(Duration::from_millis(80));
        assert!(out_rx.try_recv().is_err(), "burst must emit only once");

        // Two separate bursts without draining -> deduplicated to 1 unread event.
        // Both have to be over before the event is read, also on a busy machine.
        sig_tx.send(Signal::Activity).expect("send burst 1");
        thread::sleep(Duration::from_millis(300));
        sig_tx.send(Signal::Activity).expect("send burst 2");
        thread::sleep(Duration::from_millis(300));

        assert_eq!(out_rx.try_recv(), Ok(WatchEvent::DataChanged));
        assert!(
            out_rx.try_recv().is_err(),
            "unread events must be deduplicated"
        );

        sig_tx.send(Signal::Stop).expect("send stop");
        handle.join().expect("worker joined cleanly");
    }

    #[test]
    fn debounce_loop_fires_during_continuous_activity() {
        let (sig_tx, out_rx, handle) =
            spawn_loop(Duration::from_millis(40), Duration::from_millis(150));
        let done = Arc::new(AtomicBool::new(false));
        let sender = thread::spawn({
            let (sig_tx, done) = (sig_tx.clone(), Arc::clone(&done));
            move || {
                // Bounded so that a regression fails instead of hanging.
                let until = Instant::now() + Duration::from_secs(5);
                while !done.load(Ordering::Relaxed) && Instant::now() < until {
                    sig_tx.send(Signal::Activity).expect("send activity");
                    thread::sleep(Duration::from_millis(10));
                }
            }
        });

        // Twice: firing must start a new window for the continuing burst.
        for _ in 0..2 {
            assert_eq!(
                out_rx.recv_timeout(Duration::from_secs(2)),
                Ok(WatchEvent::DataChanged)
            );
        }

        done.store(true, Ordering::Relaxed);
        sender.join().expect("sender joined");
        sig_tx.send(Signal::Stop).expect("send stop");
        handle.join().expect("worker joined cleanly");
    }

    #[test]
    fn whole_directory_swaps_are_relevant_but_directory_modifies_are_not() {
        let root = Path::new("/data/floret");
        let entry_changes = [
            EventKind::Create(CreateKind::Folder),
            EventKind::Remove(RemoveKind::Folder),
            EventKind::Modify(ModifyKind::Name(RenameMode::From)),
            EventKind::Modify(ModifyKind::Name(RenameMode::To)),
        ];
        let other_changes = [
            EventKind::Any,
            EventKind::Modify(ModifyKind::Any),
            EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::WriteTime)),
        ];
        let relevant = |kind, path: &str| {
            let event = notify::Event::new(kind).add_path(PathBuf::from(path));
            changes_in(root, root, &event).is_some_and(|changes| changes.is_incomplete)
        };

        for dir in ["/data/floret/notes", "/data/floret/meta"] {
            for kind in entry_changes {
                assert!(relevant(kind, dir), "expected {kind:?} {dir}");
            }
            for kind in other_changes {
                assert!(!relevant(kind, dir), "ignored {kind:?} {dir}");
            }
        }
        for dir in [
            "/data/floret/images",
            "/data/floret/notes.old",
            "/data/floret/notes/sub",
            "/data/floret-backup/notes",
        ] {
            for kind in entry_changes {
                assert!(!relevant(kind, dir), "ignored {kind:?} {dir}");
            }
        }
    }

    #[test]
    fn removing_or_renaming_the_root_loses_the_watch() {
        let root = Path::new("/data/floret");
        let lost = |kind, path: &str| {
            let event = notify::Event::new(kind).add_path(PathBuf::from(path));
            is_root_lost_event(root, root, &event)
        };

        assert!(lost(EventKind::Remove(RemoveKind::Folder), "/data/floret"));
        assert!(lost(
            EventKind::Modify(ModifyKind::Name(RenameMode::From)),
            "/data/floret"
        ));
        assert!(!lost(EventKind::Create(CreateKind::Folder), "/data/floret"));
        assert!(!lost(EventKind::Modify(ModifyKind::Any), "/data/floret"));
        assert!(!lost(
            EventKind::Remove(RemoveKind::Folder),
            "/data/floret/notes"
        ));
    }

    #[test]
    fn errors_that_blind_the_watch_are_fatal() {
        let root = Path::new("/data/floret");
        let fatal = |error: notify::Error| is_fatal_error(root, root, &error);
        let at = |path: &str| notify::Error::generic("boom").add_path(PathBuf::from(path));

        assert!(fatal(notify::Error::generic("backend died")));
        assert!(fatal(at("/data/floret")));
        assert!(fatal(at("/data/floret/notes")));
        assert!(!fatal(at("/data/floret/images/sub")));
        assert!(!fatal(
            notify::Error::new(notify::ErrorKind::MaxFilesWatch)
                .add_path(PathBuf::from("/data/floret/notes"))
        ));
    }

    #[test]
    fn directory_identity_tells_replacements_apart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("data");
        assert_eq!(directory_identity(&path), None);

        std::fs::create_dir(&path).expect("create");
        let first = directory_identity(&path).expect("identity");
        assert_eq!(directory_identity(&path), Some(first));

        // Keeping the first directory alive prevents inode reuse.
        std::fs::rename(&path, dir.path().join("old")).expect("rename away");
        std::fs::create_dir(&path).expect("recreate");
        assert_ne!(directory_identity(&path), Some(first));

        std::fs::write(dir.path().join("file"), "x").expect("write file");
        assert_eq!(directory_identity(&dir.path().join("file")), None);
    }

    #[test]
    fn debounce_loop_stop_wakes_immediately_during_long_debounce() {
        let (sig_tx, _out_rx, handle) =
            spawn_loop(Duration::from_secs(60), Duration::from_secs(120));

        sig_tx.send(Signal::Activity).expect("enter debounce wait");
        thread::sleep(Duration::from_millis(20));

        let started = Instant::now();
        sig_tx.send(Signal::Stop).expect("send stop");
        handle.join().expect("worker joined cleanly");
        assert!(
            started.elapsed() < Duration::from_millis(250),
            "stop signal took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn debounce_loop_zero_duration_emits_immediately() {
        let (sig_tx, out_rx, handle) = spawn_loop(Duration::ZERO, DEFAULT_MAX_WAIT);

        sig_tx.send(Signal::Activity).expect("send activity");
        assert_eq!(
            out_rx.recv_timeout(Duration::from_millis(250)),
            Ok(WatchEvent::DataChanged)
        );

        sig_tx.send(Signal::Stop).expect("send stop");
        handle.join().expect("worker joined cleanly");
    }
}
