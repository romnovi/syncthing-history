//! Holds the current index and refreshes it only when someone is looking.

use crate::{
    config::Config,
    files,
    index::{Index, Listing},
    scan::{discover, has_entries, scan},
    versions::{Tag, tagged_paths},
};
use std::{
    collections::HashSet,
    fs::File,
    io,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Semaphore;

/// How long the first scan waits for Syncthing to start.
const STARTUP: Duration = Duration::from_secs(30);

pub struct Folder {
    pub name: String,
    live: PathBuf,
    versions: PathBuf,
    /// False when the synced folder itself is not visible, in which case a
    /// missing file says nothing about whether it was deleted.
    live_mounted: bool,
    pub index: Index,
    pub skipped: usize,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Snapshot {
    pub folders: Arc<Vec<Folder>>,
    pub problems: Vec<String>,
    pub devices: Devices,
    /// Unix time the scan finished; `None` before the first one.
    pub scanned: Option<i64>,
    /// Goes up whenever there is something new, so at least once per scan.
    pub number: u64,
}

/// What Syncthing said about the user's devices.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Devices {
    /// The first seven characters of their IDs, and their names.
    pub names: Vec<(String, String)>,
    /// Why it could not be asked.
    pub problem: Option<String>,
}

/// The file as it is now, outside the version directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    File { written: i64, size: u64 },
    Gone,
    Unknown,
}

impl Folder {
    /// `path` must come from the index, never directly from a request.
    pub fn live(&self, path: &str) -> Live {
        if !self.live_mounted {
            return Live::Unknown;
        }
        match files::stat(&self.live, path) {
            Ok(stat) if stat.is_file => Live::File { written: stat.mtime, size: stat.size },
            Ok(_) => Live::Gone,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Live::Gone,
            Err(_) => Live::Unknown,
        }
    }

    /// Lists one directory. If the synced folder is not visible, no file counts as
    /// deleted.
    pub fn list(&self, dir: &str, deleted: bool) -> Listing<'_> {
        self.index.list(dir, deleted || !self.live_mounted)
    }

    /// Opens the current file.
    pub fn open_live(&self, path: &str) -> io::Result<(File, u64)> {
        files::open_file(&self.live, path)
    }

    /// Opens a saved version.
    pub fn open_version(&self, path: &str, tag: Tag) -> io::Result<(File, u64)> {
        let mut result = Err(io::ErrorKind::NotFound.into());
        for name in tagged_paths(path, tag) {
            result = files::open_file(&self.versions, &name);
            if !result.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
                break;
            }
        }
        result
    }
}

pub struct Store {
    pub config: Config,
    /// Limits how many diffs are computed, or files searched, and held in memory at once.
    pub diffs: Arc<Semaphore>,
    state: Mutex<State>,
}

struct State {
    snapshot: Arc<Snapshot>,
    scanning: bool,
    finished: Option<Instant>,
}

impl Store {
    pub fn new(config: Config) -> Arc<Store> {
        let state = State { snapshot: Arc::default(), scanning: false, finished: None };
        Arc::new(Store { config, diffs: Arc::new(Semaphore::new(2)), state: Mutex::new(state) })
    }

    /// A panic elsewhere cannot leave the state half changed, so it stays usable.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.state().snapshot.clone()
    }

    pub fn is_scanning(&self) -> bool {
        self.state().scanning
    }

    /// Returns a scan to run if the index is outdated, or always when forced.
    /// There is only one at a time.
    pub fn start_scan(self: &Arc<Self>, force: bool) -> Option<Scan> {
        let mut state = self.state();
        let fresh = state.finished.is_some_and(|t| t.elapsed() < self.config.index_ttl);
        if state.scanning || (fresh && !force) {
            return None;
        }
        state.scanning = true;
        Some(Scan(self.clone()))
    }
}

/// The right to scan. Dropping it, also after a panic, lets the next one start.
pub struct Scan(Arc<Store>);

impl Drop for Scan {
    fn drop(&mut self) {
        self.0.state().scanning = false;
    }
}

impl Scan {
    /// Reads everything from disk and swaps the result in.
    pub fn run(self) {
        let config = &self.0.config;
        let (paths, mut problems) = discover(&config.scan, config.scan_depth);
        let folders: Vec<Folder> = paths
            .into_iter()
            .map(|p| {
                let result = scan(&p, &config.tz);
                Folder {
                    live_mounted: has_entries(&p.live),
                    name: p.name,
                    live: p.live,
                    versions: p.versions,
                    index: result.index,
                    skipped: result.skipped,
                    error: result.error,
                }
            })
            .collect();

        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs().cast_signed());
        let ahead = |f: &Folder| {
            (0..f.index.file_count()).any(|i| f.index.versions(i).last().is_some_and(|v| v.replaced > now + 120))
        };
        if folders.iter().any(ahead) {
            problems.push(format!(
                "Some versions are dated in the future. TZ is {}; set it to the time zone Syncthing uses.",
                config.tz_name
            ));
        }
        // The same directory may be listed twice in the settings.
        let mut seen = HashSet::new();
        problems.retain(|p| seen.insert(p.clone()));

        let folders = Arc::new(folders);
        let before = self.0.snapshot();
        let publish = |devices: &Devices| {
            let mut state = self.0.state();
            state.snapshot = Arc::new(Snapshot {
                folders: folders.clone(),
                problems: problems.clone(),
                devices: devices.clone(),
                scanned: Some(now),
                number: state.snapshot.number + 1,
            });
            state.finished = Some(Instant::now());
        };
        // Syncthing is only asked if there is a conflict, as the names are not shown
        // anywhere else.
        let conflicts = folders.iter().any(|f| f.index.conflicts().len() > 0);
        let Some(syncthing) = config.syncthing.as_ref().filter(|_| conflicts) else {
            return publish(&Devices::default());
        };
        // The files can be seen while waiting for the answer.
        publish(&before.devices);
        // After a restart of the machine, Syncthing may only be starting too.
        let patience = if before.scanned.is_none() { STARTUP } else { Duration::ZERO };
        let devices = match syncthing.device_names(patience) {
            Ok(names) => Devices { names, problem: None },
            // It may just be restarting, so the names from before are still right.
            Err(e) => Devices {
                names: before.devices.names.clone(),
                problem: Some(format!("Cannot get the names of your devices from Syncthing: {e}")),
            },
        };
        if devices != before.devices {
            publish(&devices);
        }
    }
}
