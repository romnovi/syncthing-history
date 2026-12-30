//! The HTTP API, described in openapi.yaml. Everything is read-only.

use crate::{
    assets,
    conflicts::{ConflictCopy, copies_of},
    content, diff,
    index::{UNKNOWN, Version},
    query::{self, Change as ChangeKind, Cursor},
    store::{Folder, Live, Snapshot, Store},
    text::{self, TextInfo},
    versions::{Tag, tagged_paths},
};
use axum::{
    Json, Router,
    body::Body,
    extract::{FromRequestParts, Query, Request, State},
    http::{HeaderValue, StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    borrow::Cow,
    cmp::Reverse,
    fmt::Write as _,
    fs::File,
    io::{self, Read},
    net::IpAddr,
    str::FromStr,
    sync::Arc,
};
use tokio_util::io::ReaderStream;

const PAGE: usize = 50;
const MAX_PAGE: usize = 1000;
const MAX_DIR_FILES: usize = 1000;
const MAX_RESULTS: usize = 100;
const MAX_CONFLICTS: usize = 1000;
/// Version id of the current file.
const LIVE: &str = "live";

type App = Arc<Store>;
type ApiResult<T> = Result<Json<T>, ApiError>;

pub fn router(store: App) -> Router {
    let api = Router::new()
        .route("/status", get(status))
        .route("/scans", post(start_scan))
        .route("/changes", get(changes))
        .route("/conflicts", get(conflicts))
        .route("/directory", get(directory))
        .route("/files", get(files))
        .route("/matches", get(matches))
        .route("/versions", get(versions))
        .route("/diff", get(diff))
        .route("/text", get(text))
        .route("/content", get(content))
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "no such endpoint") });
    Router::new()
        .nest("/api", api)
        .fallback(get(assets::serve))
        .layer(middleware::from_fn_with_state(store.clone(), check_host))
        // Added after the host check, so container health checks always work.
        .route("/healthz", get(|| async { "ok" }))
        .layer(middleware::map_response(add_headers))
        .with_state(store)
}

struct ApiError(StatusCode, Cow<'static, str>);

impl ApiError {
    const fn new(status: StatusCode, message: &'static str) -> ApiError {
        ApiError(status, Cow::Borrowed(message))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        #[derive(Serialize)]
        struct Body {
            error: Cow<'static, str>,
        }
        (self.0, Json(Body { error: self.1 })).into_response()
    }
}

/// Parameters from the URL. Unlike `Query`, it reports mistakes as JSON.
struct Params<T>(T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Params<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        match Query::from_request_parts(parts, state).await {
            Ok(Query(params)) => Ok(Params(params)),
            Err(e) => Err(ApiError(StatusCode::BAD_REQUEST, e.body_text().into())),
        }
    }
}

/// Stops DNS rebinding, where a public site points its own name at this server
/// and then reads it through the visitor's browser. That needs a host name, so
/// addresses and localhost are always fine.
async fn check_host(State(store): State<App>, request: Request, next: Next) -> Response {
    let host = request.headers().get(header::HOST).map(|h| h.to_str().unwrap_or("?"));
    if host.is_none_or(|host| host_allowed(host, &store.config.allowed_hosts)) {
        return next.run(request).await;
    }
    let help = "This host name is not allowed.\n\nAdd it to the ALLOWED_HOSTS setting of syncthing-history, \
                for example ALLOWED_HOSTS=nas.local\n";
    (StatusCode::FORBIDDEN, help).into_response()
}

fn host_allowed(host: &str, allowed: &[String]) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let address = name.trim_start_matches('[').trim_end_matches(']');
    address.parse::<IpAddr>().is_ok()
        || name.eq_ignore_ascii_case("localhost")
        || allowed.iter().any(|a| a == "*" || a.eq_ignore_ascii_case(name))
}

async fn add_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    for (name, value) in [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; frame-ancestors 'self'; base-uri 'none'; form-action 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        headers.entry(name).or_insert(HeaderValue::from_static(value));
    }
    headers.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    response
}

/// Starts a scan in the background if one is due.
pub fn refresh(store: &App, force: bool) {
    if let Some(scan) = store.start_scan(force) {
        tokio::task::spawn_blocking(move || scan.run());
    }
}

/// Runs a query off the event loop, because it may touch a slow disk.
async fn with_snapshot<T: Send + 'static>(
    store: App,
    query: impl FnOnce(&Snapshot) -> Result<T, ApiError> + Send + 'static,
) -> ApiResult<T> {
    refresh(&store, false);
    let snapshot = store.snapshot();
    match tokio::task::spawn_blocking(move || query(&snapshot)).await {
        Ok(result) => result.map(Json),
        Err(_) => Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal error")),
    }
}

fn find_folder(snapshot: &Snapshot, name: &str) -> Result<usize, ApiError> {
    let found = snapshot.folders.iter().position(|f| f.name == name);
    found.ok_or(ApiError::new(StatusCode::NOT_FOUND, "no such folder"))
}

/// A file that was asked for. All paths come from the index, not from the request.
struct Found<'a> {
    folder: &'a Folder,
    path: Cow<'a, str>,
    /// `None` if only conflict copies are left of it, after a deletion won.
    file: Option<usize>,
    /// Its conflict copies: their numbers in the index, and their version ids.
    copies: Vec<(usize, String)>,
}

impl Found<'_> {
    /// Oldest first.
    fn versions(&self) -> &[Version] {
        self.file.map_or(&[], |file| self.folder.index.versions(file))
    }
}

fn find_file<'a>(snapshot: &'a Snapshot, folder: &str, path: &str) -> Result<Found<'a>, ApiError> {
    let folder = &snapshot.folders[find_folder(snapshot, folder)?];
    let copies = copies_of(&folder.index, path);
    let file = folder.index.find(path);
    let of_copy =
        |(copy, _): &(usize, String)| ConflictCopy::parse(folder.index.path(*copy)).map(|c| c.original.into());
    let path = file.map(|f| folder.index.path(f).into()).or_else(|| copies.first().and_then(of_copy));
    let path = path.ok_or(ApiError::new(StatusCode::NOT_FOUND, "no such file"))?;
    Ok(Found { folder, path, file, copies })
}

/// The current file, which may not be in the index if there is a conflict copy of it.
/// If it exists nevertheless, Syncthing may ignore it, and nothing may be told about it.
fn current(folder: &Folder, path: &str) -> Live {
    match folder.live(path) {
        Live::File { .. } if folder.index.find(path).is_none() => Live::Unknown,
        live => live,
    }
}

/// The `next` value of an earlier answer. Empty or missing for the first one.
fn parse_cursor<T: FromStr>(cursor: Option<&str>) -> Result<Option<T>, ApiError> {
    let cursor = cursor.filter(|c| !c.is_empty()).map(str::parse).transpose();
    cursor.map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "bad cursor"))
}

/// An empty or missing folder name means all folders.
fn folder_filter(snapshot: &Snapshot, name: Option<&str>) -> Result<Option<usize>, ApiError> {
    name.filter(|n| !n.is_empty()).map(|n| find_folder(snapshot, n)).transpose()
}

#[derive(Serialize)]
struct Status {
    /// Of this program, not of a file.
    version: &'static str,
    folders: Vec<FolderInfo>,
    problems: Vec<String>,
    scanning: bool,
    scanned: Option<i64>,
    /// Changes whenever there is a new index.
    scan: u64,
    time_zone: String,
}

#[derive(Serialize)]
struct FolderInfo {
    name: String,
    files: usize,
    versions: usize,
    conflicts: usize,
    bytes: u64,
    skipped: usize,
    error: Option<String>,
}

async fn status(State(store): State<App>) -> Json<Status> {
    refresh(&store, false);
    // Read before the snapshot: a scan ending in between is then reported as
    // still running, and the UI asks again instead of missing the result.
    let scanning = store.is_scanning();
    let snapshot = store.snapshot();
    let info = |f: &Folder| FolderInfo {
        name: f.name.clone(),
        files: f.index.file_count(),
        versions: f.index.version_count(),
        conflicts: f.index.conflicts().len(),
        bytes: f.index.bytes,
        skipped: f.skipped,
        error: f.error.clone(),
    };
    Json(Status {
        version: env!("CARGO_PKG_VERSION"),
        folders: snapshot.folders.iter().map(info).collect(),
        problems: snapshot.problems.iter().chain(&snapshot.devices.problem).cloned().collect(),
        scanning,
        scanned: snapshot.scanned,
        scan: snapshot.number,
        time_zone: store.config.tz_name.clone(),
    })
}

async fn start_scan(State(store): State<App>) -> StatusCode {
    refresh(&store, true);
    StatusCode::ACCEPTED
}

#[derive(Serialize)]
struct VersionInfo {
    id: String,
    replaced: i64,
    /// Missing for trash can files, which only keep the time of replacement.
    written: Option<i64>,
    size: u64,
}

impl From<&Version> for VersionInfo {
    fn from(v: &Version) -> Self {
        let written = (v.written != UNKNOWN).then_some(v.written);
        VersionInfo { id: v.tag.id(), replaced: v.replaced, written, size: v.size }
    }
}

#[derive(Deserialize)]
struct ChangesQuery {
    folder: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
}

#[derive(Serialize)]
struct ChangeList {
    items: Vec<Change>,
    /// Pass as `cursor` to get the next page, which can be empty.
    next: Option<String>,
}

#[derive(Serialize)]
struct Change {
    folder: String,
    path: String,
    kind: &'static str,
    time: i64,
    /// The version that was replaced, if there was one.
    from: Option<String>,
    /// The version that came after it, `live` if that is the current file.
    to: Option<String>,
}

async fn changes(State(store): State<App>, Params(q): Params<ChangesQuery>) -> ApiResult<ChangeList> {
    let cursor = parse_cursor::<Cursor>(q.cursor.as_deref())?;
    let limit = q.limit.unwrap_or(PAGE).clamp(1, MAX_PAGE);
    with_snapshot(store, move |snapshot| {
        let folder = folder_filter(snapshot, q.folder.as_deref())?;
        let events = query::events(snapshot, folder, cursor, limit);
        let mut items = Vec::new();
        for event in &events {
            let folder = &snapshot.folders[event.folder];
            let change = query::change(folder, event);
            let path = folder.index.path(event.file);
            if change == ChangeKind::Added
                && let Some(ConflictCopy { original, id, .. }) = ConflictCopy::parse(path)
            {
                let (folder, time) = (folder.name.clone(), event.time());
                items.push(Change { folder, path: original, kind: "conflict", time, from: None, to: Some(id) });
                continue;
            }
            let versions = folder.index.versions(event.file);
            let to = match event.version.and_then(|v| versions.get(v + 1)) {
                Some(version) => Some(version.tag.id()),
                None => matches!(change, ChangeKind::Added | ChangeKind::Changed).then(|| LIVE.to_owned()),
            };
            items.push(Change {
                folder: folder.name.clone(),
                path: path.to_owned(),
                kind: match change {
                    ChangeKind::Added => "added",
                    ChangeKind::Changed => "changed",
                    ChangeKind::Deleted => "deleted",
                    ChangeKind::Unknown => "unknown",
                },
                time: event.time(),
                from: event.version.map(|v| versions[v].tag.id()),
                to,
            });
        }
        let next = if events.len() < limit { None } else { Cursor::after(cursor, &events) };
        Ok(ChangeList { items, next: next.map(|c| c.to_string()) })
    })
    .await
}

#[derive(Deserialize)]
struct ConflictsQuery {
    folder: Option<String>,
}

#[derive(Serialize)]
struct ConflictList {
    conflicts: Vec<Conflict>,
    truncated: bool,
}

#[derive(Serialize)]
struct Conflict {
    folder: String,
    /// The file that the conflict is about, not the copy.
    path: String,
    version: String,
    /// When the copy arrived or was last changed.
    changed: i64,
    /// Of the file, which can be gone.
    state: &'static str,
    winner: Option<Device>,
}

/// The device whose change won a conflict.
#[derive(Serialize)]
struct Device {
    /// The first characters of its ID.
    id: String,
    /// From Syncthing, if it may be asked.
    name: Option<String>,
}

fn winner(copy: &mut ConflictCopy, names: &[(String, String)]) -> Option<Device> {
    let id = copy.winner.take()?;
    let name = names.iter().find(|(device, _)| *device == id).map(|(_, name)| name.clone());
    Some(Device { id, name })
}

async fn conflicts(State(store): State<App>, Params(q): Params<ConflictsQuery>) -> ApiResult<ConflictList> {
    with_snapshot(store, move |snapshot| {
        let wanted = folder_filter(snapshot, q.folder.as_deref())?;
        let folders = snapshot.folders.iter().enumerate().filter(|(f, _)| wanted.is_none_or(|w| w == *f));
        let mut copies: Vec<_> = folders.flat_map(|(_, f)| f.index.conflicts().map(move |copy| (f, copy))).collect();
        // Copies that arrived together, such as in a new folder, by the time in their names.
        copies.sort_by_cached_key(|(folder, copy)| {
            Reverse((folder.index.changed(*copy), ConflictCopy::parse(folder.index.path(*copy)).map(|c| c.made)))
        });
        let truncated = copies.len() > MAX_CONFLICTS;
        copies.truncate(MAX_CONFLICTS);
        let info = |(folder, copy): (&Folder, usize)| {
            let path = folder.index.path(copy);
            // Resolved since the last scan.
            if folder.live(path) == Live::Gone {
                return None;
            }
            let changed = folder.index.changed(copy);
            let mut copy = ConflictCopy::parse(path)?;
            Some(Conflict {
                folder: folder.name.clone(),
                winner: winner(&mut copy, &snapshot.devices.names),
                version: copy.id,
                changed,
                state: state(current(folder, &copy.original)),
                path: copy.original,
            })
        };
        Ok(ConflictList { conflicts: copies.into_iter().filter_map(info).collect(), truncated })
    })
    .await
}

#[derive(Deserialize)]
struct DirectoryQuery {
    folder: String,
    /// Empty for the folder itself.
    #[serde(default)]
    path: String,
    #[serde(default)]
    deleted: bool,
}

#[derive(Serialize)]
struct Directory {
    dirs: Vec<Subdirectory>,
    files: Vec<FileInfo>,
    /// True when the directory has more files than are returned.
    truncated: bool,
}

#[derive(Serialize)]
struct Subdirectory {
    name: String,
    files: usize,
}

#[derive(Serialize)]
struct FileInfo {
    folder: String,
    path: String,
    versions: usize,
    changed: i64,
    /// `live`, `deleted` or `unknown`.
    state: &'static str,
    /// Set if it is a conflict copy, and still exists.
    conflict_of: Option<ConflictOf>,
}

fn state(live: Live) -> &'static str {
    match live {
        Live::File { .. } => "live",
        Live::Gone => "deleted",
        Live::Unknown => "unknown",
    }
}

fn file_info(folder: &Folder, file: usize) -> FileInfo {
    let path = folder.index.path(file);
    let live = folder.live(path);
    FileInfo {
        folder: folder.name.clone(),
        path: path.to_owned(),
        versions: folder.index.versions(file).len(),
        changed: folder.index.changed(file),
        state: state(live),
        conflict_of: conflict_of(folder, file, live),
    }
}

/// The file that this one is a conflict copy of. Once a copy is deleted, it is not one
/// of the versions of that file any more.
fn conflict_of(folder: &Folder, file: usize, live: Live) -> Option<ConflictOf> {
    let exists = matches!(live, Live::File { .. }) && folder.index.exists(file);
    let copy = ConflictCopy::parse(folder.index.path(file)).filter(|_| exists)?;
    Some(ConflictOf { path: copy.original, version: copy.id })
}

async fn directory(State(store): State<App>, Params(q): Params<DirectoryQuery>) -> ApiResult<Directory> {
    with_snapshot(store, move |snapshot| {
        let folder = &snapshot.folders[find_folder(snapshot, &q.folder)?];
        let listing = folder.list(q.path.trim_matches('/'), q.deleted);
        Ok(Directory {
            dirs: listing
                .dirs
                .iter()
                .map(|(name, files)| Subdirectory { name: (*name).to_owned(), files: *files })
                .collect(),
            files: listing.files.iter().take(MAX_DIR_FILES).map(|f| file_info(folder, *f)).collect(),
            truncated: listing.files.len() > MAX_DIR_FILES,
        })
    })
    .await
}

#[derive(Deserialize)]
struct FilesQuery {
    #[serde(default)]
    q: String,
    folder: Option<String>,
}

#[derive(Serialize)]
struct FileList {
    files: Vec<FileInfo>,
    truncated: bool,
}

async fn files(State(store): State<App>, Params(q): Params<FilesQuery>) -> ApiResult<FileList> {
    with_snapshot(store, move |snapshot| {
        let folder = folder_filter(snapshot, q.folder.as_deref())?;
        let (hits, truncated) = query::search(snapshot, folder, &q.q, MAX_RESULTS);
        let files = hits.iter().map(|(folder, file)| file_info(&snapshot.folders[*folder], *file)).collect();
        Ok(FileList { files, truncated })
    })
    .await
}

#[derive(Deserialize)]
struct MatchesQuery {
    #[serde(default)]
    q: String,
    folder: Option<String>,
    cursor: Option<String>,
}

#[derive(Serialize)]
struct MatchList {
    matches: Vec<Match>,
    searched: usize,
    total: usize,
    /// Pass as `cursor` to continue.
    next: Option<String>,
}

#[derive(Serialize)]
struct Match {
    folder: String,
    path: String,
    state: &'static str,
    /// Whether the file is a conflict copy, by its name.
    conflict: bool,
    /// The newest version that matches.
    version: String,
    line: usize,
    text: String,
}

async fn matches(State(store): State<App>, Params(q): Params<MatchesQuery>) -> ApiResult<MatchList> {
    let cursor = parse_cursor(q.cursor.as_deref())?;
    let limit = store.config.max_diff_bytes;
    let permit = store.diffs.clone().acquire_owned().await;
    with_snapshot(store, move |snapshot| {
        // Held until the work is done, even if the browser stops waiting.
        let _permit = permit;
        let folder = folder_filter(snapshot, q.folder.as_deref())?;
        let portion = content::search(snapshot, folder, &q.q, cursor.as_ref(), limit);
        let info = |m: content::Match| {
            let folder = &snapshot.folders[m.folder];
            let path = folder.index.path(m.file);
            Match {
                folder: folder.name.clone(),
                path: path.to_owned(),
                state: state(folder.live(path)),
                conflict: ConflictCopy::parse(path).is_some(),
                version: m.version.map_or_else(|| LIVE.to_owned(), Tag::id),
                line: m.line,
                text: m.text,
            }
        };
        Ok(MatchList {
            matches: portion.matches.into_iter().map(info).collect(),
            searched: portion.searched,
            total: portion.total,
            next: portion.next.map(|p| p.to_string()),
        })
    })
    .await
}

#[derive(Serialize)]
struct FileVersions {
    folder: String,
    path: String,
    state: &'static str,
    /// Only known for a file without versions.
    added: Option<i64>,
    live: Option<LiveInfo>,
    /// Newest first.
    versions: Vec<VersionInfo>,
    /// The one with the latest content first.
    conflicts: Vec<ConflictInfo>,
    /// Set if this file is a conflict copy itself, and still exists.
    conflict_of: Option<ConflictOf>,
}

#[derive(Serialize)]
struct ConflictInfo {
    id: String,
    /// The name that the copy has on disk.
    name: String,
    written: i64,
    size: u64,
    winner: Option<Device>,
}

#[derive(Serialize)]
struct ConflictOf {
    path: String,
    version: String,
}

#[derive(Serialize)]
struct LiveInfo {
    written: i64,
    size: u64,
}

#[derive(Deserialize)]
struct VersionsQuery {
    folder: String,
    path: String,
}

async fn versions(State(store): State<App>, Params(q): Params<VersionsQuery>) -> ApiResult<FileVersions> {
    with_snapshot(store, move |snapshot| {
        let found = find_file(snapshot, &q.folder, &q.path)?;
        let folder = found.folder;
        let live = current(folder, &found.path);
        let versions = found.versions();
        let copy = |(copy, _): &(usize, String)| {
            let path = folder.index.path(*copy);
            let Live::File { written, size } = folder.live(path) else { return None };
            let mut copy = ConflictCopy::parse(path)?;
            let name = path.rsplit('/').next().unwrap_or_default().to_owned();
            Some(ConflictInfo { winner: winner(&mut copy, &snapshot.devices.names), id: copy.id, name, written, size })
        };
        let mut conflicts: Vec<_> = found.copies.iter().filter_map(copy).collect();
        conflicts.sort_by_key(|c| Reverse(c.written));
        Ok(FileVersions {
            folder: folder.name.clone(),
            path: found.path.to_string(),
            state: state(live),
            added: found.file.filter(|_| versions.is_empty()).map(|file| folder.index.changed(file)),
            live: match live {
                Live::File { written, size } => Some(LiveInfo { written, size }),
                _ => None,
            },
            versions: versions.iter().rev().map(Into::into).collect(),
            conflicts,
            conflict_of: found.file.and_then(|file| conflict_of(folder, file, live)),
        })
    })
    .await
}

/// Opens a version by its id. Also returns the name it has on disk.
fn open(found: &Found<'_>, id: &str) -> Result<(File, u64, String), ApiError> {
    const GONE: ApiError = ApiError::new(StatusCode::NOT_FOUND, "this version no longer exists");
    let (folder, path) = (found.folder, &*found.path);
    let (opened, name) = if id == LIVE {
        // See `current`.
        found.file.ok_or(GONE)?;
        (folder.open_live(path), path.to_owned())
    } else if let Some((copy, _)) = found.copies.iter().find(|(_, copy)| copy == id) {
        let path = folder.index.path(*copy);
        (folder.open_live(path), path.to_owned())
    } else {
        let version = found.versions().iter().find(|v| v.tag.id() == id).ok_or(GONE)?;
        (folder.open_version(path, version.tag), tagged_paths(path, version.tag).swap_remove(0))
    };
    match opened {
        Ok((file, size)) => Ok((file, size, name.rsplit('/').next().unwrap_or_default().to_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(GONE),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            Err(ApiError::new(StatusCode::FORBIDDEN, "no permission to read this file"))
        }
        Err(_) => Err(UNREADABLE),
    }
}

const UNREADABLE: ApiError = ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "this file could not be read");

/// How many times larger than usual a file may be if that is asked for.
/// A comparison needs several times as much memory as the files.
const LARGE: u64 = 10;

/// Reads a version, up to `limit` bytes. Also returns whether there is more, and
/// then ends with the last full line.
fn read(found: &Found<'_>, id: &str, limit: u64) -> Result<(Vec<u8>, bool), ApiError> {
    let (file, size, _) = open(found, id)?;
    let mut bytes = Vec::with_capacity(usize::try_from(size.min(limit)).unwrap_or(0));
    // The file may be growing, so the size alone is not a safe limit.
    file.take(limit).read_to_end(&mut bytes).map_err(|_| UNREADABLE)?;
    if size > limit {
        text::cut(&mut bytes);
    }
    Ok((bytes, size > limit))
}

/// Returns `None` if it is not text. Without a single full line, the first part
/// of a file cannot be told from binary content.
fn decode(bytes: Vec<u8>, cut: bool) -> Option<text::Text> {
    if cut && bytes.is_empty() { None } else { text::decode(bytes) }
}

/// Runs work that holds whole files in memory, so not too much of it at once.
async fn with_files(
    store: App,
    work: impl FnOnce(&Snapshot) -> Result<Response, ApiError> + Send + 'static,
) -> Result<Response, ApiError> {
    refresh(&store, false);
    let snapshot = store.snapshot();
    let permit = store.diffs.clone().acquire_owned().await;
    let work = move || {
        // Held until the work is done, even if the browser stops waiting.
        let _permit = permit;
        work(&snapshot)
    };
    tokio::task::spawn_blocking(work).await.map_err(|_| UNREADABLE)?
}

#[derive(Deserialize)]
struct DiffQuery {
    folder: String,
    path: String,
    from: String,
    to: String,
    /// Include all unchanged lines.
    #[serde(default)]
    unchanged: bool,
    /// Compare large files too, instead of only their first part.
    #[serde(default)]
    large: bool,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Diff<'a> {
    Text {
        identical: bool,
        from: TextInfo,
        to: TextInfo,
        /// Set if only so many bytes at the start of a version were used.
        limit: Option<u64>,
        #[serde(flatten)]
        changes: diff::Changes<'a>,
    },
    Binary {
        identical: bool,
    },
    TooLarge {
        limit: u64,
    },
}

async fn diff(State(store): State<App>, Params(q): Params<DiffQuery>) -> Result<Response, ApiError> {
    let limit = store.config.max_diff_bytes.saturating_mul(if q.large { LARGE } else { 1 });
    with_files(store, move |snapshot| {
        let found = find_file(snapshot, &q.folder, &q.path)?;
        let (from, from_cut) = read(&found, &q.from, limit)?;
        let (to, to_cut) = read(&found, &q.to, limit)?;
        let cut = from_cut || to_cut;
        let identical = !cut && from == to;
        let (Some(from), Some(to)) = (decode(from, from_cut), decode(to, to_cut)) else {
            let answer = if cut { Diff::TooLarge { limit } } else { Diff::Binary { identical } };
            return Ok(Json(answer).into_response());
        };
        let changes = diff::compare(&from.content, &to.content, q.unchanged, (from_cut, to_cut));
        let limit = cut.then_some(limit);
        Ok(Json(Diff::Text { identical, from: from.info, to: to.info, limit, changes }).into_response())
    })
    .await
}

#[derive(Deserialize)]
struct TextQuery {
    folder: String,
    path: String,
    version: String,
    /// The line to show if the text is too long to show all of it.
    #[serde(default)]
    line: u32,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum VersionText<'a> {
    Text {
        info: TextInfo,
        /// Set if only so many bytes at the start of the version were used.
        limit: Option<u64>,
        #[serde(flatten)]
        part: diff::Part<'a>,
    },
    Binary,
    TooLarge {
        limit: u64,
    },
}

async fn text(State(store): State<App>, Params(q): Params<TextQuery>) -> Result<Response, ApiError> {
    let limit = store.config.max_diff_bytes;
    with_files(store, move |snapshot| {
        let found = find_file(snapshot, &q.folder, &q.path)?;
        let (bytes, cut) = read(&found, &q.version, limit)?;
        let Some(text) = decode(bytes, cut) else {
            return Ok(Json(if cut { VersionText::TooLarge { limit } } else { VersionText::Binary }).into_response());
        };
        let part = diff::part(&text.content, q.line);
        Ok(Json(VersionText::Text { info: text.info, limit: cut.then_some(limit), part }).into_response())
    })
    .await
}

#[derive(Deserialize)]
struct ContentQuery {
    folder: String,
    path: String,
    version: String,
}

/// Downloads a version. Old files are untrusted, so the browser is told in
/// several ways not to display them on this origin.
async fn content(State(store): State<App>, Params(q): Params<ContentQuery>) -> Result<Response, ApiError> {
    let snapshot = store.snapshot();
    let work = move || {
        let found = find_file(&snapshot, &q.folder, &q.path)?;
        open(&found, &q.version)
    };
    let (file, size, name) = tokio::task::spawn_blocking(work).await.map_err(|_| UNREADABLE)??;
    let file = tokio::io::AsyncReadExt::take(tokio::fs::File::from_std(file), size);
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
        (header::CONTENT_LENGTH, size.to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{}", percent_encode(&name))),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".to_owned()),
    ];
    Ok((headers, Body::from_stream(ReaderStream::with_capacity(file, 64 * 1024))).into_response())
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(char::from(byte)),
            _ => {
                let _ = write!(out, "%{byte:02X}"); // writing to a string cannot fail
            }
        }
    }
    out
}
