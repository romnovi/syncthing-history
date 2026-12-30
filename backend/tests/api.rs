//! Runs the real router on version directories created for each test.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};
mod openapi;

use syncthing_history::{config::Config, files, http, store::Store};
use tower::ServiceExt;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Fixture {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sth-test-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Fixture(dir)
    }

    fn file(&self, path: &str, content: impl AsRef<[u8]>, mtime: u64) -> &Self {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(mtime)).unwrap();
        self
    }

    fn store(&self, extra: &[(&str, &str)]) -> Arc<Store> {
        let dir = self.0.to_str().unwrap().to_owned();
        let config = Config::from_env(&|key| match extra.iter().find(|(k, _)| *k == key) {
            Some((_, v)) => Some(v.replace("$DIR", &dir)),
            None if key == "SCAN_DIRS" => Some(dir.clone()),
            None if key == "TZ" => Some("UTC".into()),
            None => None,
        });
        Store::new(config.unwrap())
    }

    fn app(&self, extra: &[(&str, &str)]) -> Router {
        let store = self.store(extra);
        store.start_scan(true).unwrap().run();
        http::router(store)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn get(app: &Router, uri: &str) -> (StatusCode, Value) {
    send(app, "get", uri).await
}

/// Also checks that the answer is the one the specification promises.
async fn send(app: &Router, method: &str, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder().method(method.to_uppercase().as_str()).uri(uri).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response.headers().get("content-type").map(|t| t.to_str().unwrap().to_owned());
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    openapi::check(method, uri, status.as_u16(), content_type.as_deref(), &body);
    (status, body)
}

async fn ok(app: &Router, uri: &str) -> Value {
    let (status, body) = get(app, uri).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {body}");
    body
}

fn column<'a>(rows: &'a Value, key: &str) -> Vec<&'a Value> {
    rows.as_array().unwrap().iter().map(|r| &r[key]).collect()
}

#[tokio::test]
async fn history_joins_versions_and_live_file() {
    let f = Fixture::new();
    f.file("notes/a.md", "three", 3000).file("notes/.stversions/a~19700101-010000.md", "one", 1000).file(
        "notes/.stversions/a~19700101-020000.md",
        "two!",
        2000,
    );
    let body = ok(&f.app(&[]), "/api/versions?folder=notes&path=a.md").await;
    assert_eq!(
        body,
        json!({
            "folder": "notes", "path": "a.md", "state": "live", "added": null,
            "live": {"written": 3000, "size": 5},
            "versions": [
                {"id": "19700101-020000", "replaced": 7200, "written": 2000, "size": 4},
                {"id": "19700101-010000", "replaced": 3600, "written": 1000, "size": 3},
            ],
            "conflicts": [], "conflict_of": null,
        })
    );
}

#[tokio::test]
async fn conflict_copies_belong_to_their_file() {
    let f = Fixture::new();
    f.file("n/sub/a.md", "same\nours\n", 3000)
        .file("n/sub/a.sync-conflict-20260101-000000-AAAAAAA.md", "same\nolder\n", 1000)
        .file("n/sub/a.sync-conflict-20260102-000000-BBBBBBB.md", "same\ntheirs\n", 2000)
        .file("n/.stversions/sub/a~20260101-000000.md", "same\n", 1)
        // Resolved: this copy was deleted.
        .file("n/.stversions/sub/a.sync-conflict-20260103-000000-CCCCCCC~20260104-000000.md", "x", 1)
        // Here a deletion won, and only the copy is left.
        .file("n/gone.sync-conflict-20260101-000000-AAAAAAA", "last words\n", 1000)
        .file("other/b.md", "x", 1)
        .file("other/.stfolder/marker", "", 1);
    let app = f.app(&[]);
    let (first, second) = ("conflict-20260101-000000-AAAAAAA", "conflict-20260102-000000-BBBBBBB");

    let folders = &ok(&app, "/api/status").await["folders"];
    assert_eq!(
        (column(folders, "name"), column(folders, "conflicts")),
        (vec![&json!("n"), &json!("other")], vec![&json!(3), &json!(0)])
    );

    let body = ok(&app, "/api/conflicts").await;
    let mut listed: Vec<_> =
        body["conflicts"].as_array().unwrap().iter().map(|c| (&c["path"], &c["version"], &c["state"])).collect();
    listed.sort_by_key(|(path, version, _)| (path.as_str(), version.as_str()));
    let (a, gone, live, deleted) = (json!("sub/a.md"), json!("gone"), json!("live"), json!("deleted"));
    let (one, two) = (json!(first), json!(second));
    assert_eq!(listed, [(&gone, &one, &deleted), (&a, &one, &live), (&a, &two, &live)]);
    assert_eq!(body["truncated"], false);
    assert_eq!(ok(&app, "/api/conflicts?folder=other").await["conflicts"], json!([]));
    assert_eq!(get(&app, "/api/conflicts?folder=nope").await.0, StatusCode::NOT_FOUND);

    let file = ok(&app, "/api/versions?folder=n&path=sub/a.md").await;
    let winner = |id: &str| json!({"id": id, "name": null});
    assert_eq!(
        file["conflicts"],
        json!([
            {"id": second, "name": "a.sync-conflict-20260102-000000-BBBBBBB.md", "written": 2000, "size": 12, "winner": winner("BBBBBBB")},
            {"id": first, "name": "a.sync-conflict-20260101-000000-AAAAAAA.md", "written": 1000, "size": 11, "winner": winner("AAAAAAA")},
        ])
    );
    for conflict in body["conflicts"].as_array().unwrap() {
        assert_eq!(&conflict["winner"], &winner(if conflict["version"] == second { "BBBBBBB" } else { "AAAAAAA" }));
    }
    assert_eq!((&file["conflict_of"], file["versions"].as_array().unwrap().len()), (&Value::Null, 1));
    let copy = ok(&app, "/api/versions?folder=n&path=sub/a.sync-conflict-20260102-000000-BBBBBBB.md").await;
    assert_eq!(
        (&copy["conflict_of"], &copy["conflicts"]),
        (&json!({"path": "sub/a.md", "version": second}), &json!([]))
    );

    // The copies are compared like versions, with the file and with each other.
    let diff = ok(&app, &format!("/api/diff?folder=n&path=sub/a.md&from=live&to={second}")).await;
    assert_eq!(diff["hunks"][0]["rows"], json!([[" ", "same"], ["-", "ours"], ["+", "theirs"]]));
    let diff = ok(&app, &format!("/api/diff?folder=n&path=sub/a.md&from={first}&to={second}")).await;
    assert_eq!(diff["hunks"][0]["rows"], json!([[" ", "same"], ["-", "older"], ["+", "theirs"]]));
    assert_eq!(
        get(&app, "/api/text?folder=n&path=sub/a.md&version=conflict-20260103-000000-CCCCCCC").await.0,
        StatusCode::NOT_FOUND
    );

    let file = ok(&app, "/api/versions?folder=n&path=gone").await;
    assert_eq!(
        (&file["state"], &file["added"], &file["live"], &file["versions"]),
        (&deleted, &Value::Null, &Value::Null, &json!([]))
    );
    assert_eq!(file["conflicts"][0]["id"], first);
    let text = ok(&app, &format!("/api/text?folder=n&path=gone&version={first}")).await;
    assert_eq!(text["text"], json!(["last words"]));
    let request = Request::get(format!("/api/content?folder=n&path=gone&version={first}")).body(Body::empty()).unwrap();
    let name =
        app.clone().oneshot(request).await.unwrap().headers()["content-disposition"].to_str().unwrap().to_owned();
    assert!(name.ends_with("gone.sync-conflict-20260101-000000-AAAAAAA"), "{name}");

    let changes = ok(&app, "/api/changes?folder=n").await;
    let of_kind = |kind: &str| {
        changes["items"].as_array().unwrap().iter().filter(|i| i["kind"] == kind).cloned().collect::<Vec<_>>()
    };
    assert_eq!((of_kind("conflict").len(), of_kind("added").len()), (3, 0));
    assert!(of_kind("conflict").iter().any(|i| i["path"] == "gone" && i["to"] == first && i["from"] == Value::Null));

    // The copies themselves. One that was deleted has nothing to be compared with any more.
    let of = async |copy: &str| {
        ok(&app, &format!("/api/versions?folder=n&path=sub/a.sync-conflict-{copy}.md")).await["conflict_of"].clone()
    };
    assert_eq!(of("20260102-000000-BBBBBBB").await, json!({"path": "sub/a.md", "version": second}));
    assert_eq!(of("20260103-000000-CCCCCCC").await, Value::Null);
    let files = &ok(&app, "/api/files?q=sub").await["files"];
    let copies: Vec<_> = column(files, "conflict_of").into_iter().filter(|c| !c.is_null()).collect();
    assert_eq!(
        copies,
        [&json!({"path": "sub/a.md", "version": first}), &json!({"path": "sub/a.md", "version": second})]
    );
    assert_eq!(column(&ok(&app, "/api/matches?q=theirs").await["matches"], "conflict"), [true]);
    // They arose at the time in their names, although the files are older.
    for conflict in ok(&app, "/api/conflicts").await["conflicts"].as_array().unwrap() {
        assert!(conflict["changed"].as_i64().unwrap() >= 1_767_225_600, "{conflict}");
    }

    // One is resolved, before the next scan has seen it.
    fs::remove_file(f.0.join("n/sub/a.sync-conflict-20260101-000000-AAAAAAA.md")).unwrap();
    assert_eq!(ok(&app, "/api/conflicts").await["conflicts"].as_array().unwrap().len(), 2);
    let file = ok(&app, "/api/versions?folder=n&path=sub/a.md").await;
    assert_eq!(column(&file["conflicts"], "id"), [second]);
}

#[tokio::test]
async fn a_conflict_copy_does_not_reveal_an_ignored_file() {
    let f = Fixture::new();
    f.file("n/.stfolder/marker", "", 1).file("n/.stignore", "secret.yml\n", 1).file("n/secret.yml", "password", 1000);
    let copies =
        ["secret.sync-conflict-20260101-000000-AAAAAAA.yml", ".sync-conflict-20260101-000000-AAAAAAA.stignore"];
    for copy in copies {
        f.file(&format!("n/{copy}"), "copy", 1000);
    }
    let app = f.app(&[]);
    let id = "conflict-20260101-000000-AAAAAAA";
    for path in ["secret.yml", ".stignore"] {
        let file = ok(&app, &format!("/api/versions?folder=n&path={path}")).await;
        assert_eq!((&file["state"], &file["live"]), (&json!("unknown"), &Value::Null), "{path}");
        assert_eq!(ok(&app, &format!("/api/text?folder=n&path={path}&version={id}")).await["text"], json!(["copy"]));
        for uri in [
            format!("/api/content?folder=n&path={path}&version=live"),
            format!("/api/text?folder=n&path={path}&version=live"),
            format!("/api/diff?folder=n&path={path}&from={id}&to=live"),
        ] {
            assert_eq!(get(&app, &uri).await.0, StatusCode::NOT_FOUND, "{uri}");
        }
    }
    assert_eq!(column(&ok(&app, "/api/conflicts").await["conflicts"], "state"), ["unknown", "unknown"]);
}

/// Answers one request, and returns it.
fn answer(listener: &std::net::TcpListener, answer: &str) -> String {
    use std::io::{Read, Write};
    let (mut stream, _) = listener.accept().unwrap();
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        request.push(byte[0]);
    }
    stream.write_all(answer.as_bytes()).unwrap();
    String::from_utf8(request).unwrap()
}

/// Gives one answer after the other, and returns what was asked.
fn fake_syncthing(answers: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (url, std::thread::spawn(move || answers.into_iter().map(|a| answer(&listener, a)).collect()))
}

#[tokio::test]
async fn syncthing_knows_the_names_of_devices() {
    let f = Fixture::new();
    f.file("n/.stfolder/marker", "", 1);
    for device in ["AAAAAAA", "BBBBBBB", "CCCCCCC", "DDDDDDD"] {
        f.file(&format!("n/{device}.sync-conflict-20260101-000000-{device}"), "x", 1);
    }
    let (url, syncthing) = fake_syncthing(vec![
        "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n\
        [{\"deviceID\": \"AAAAAAA-2222222\", \"name\": \"Phone\", \"paused\": false}, \
         {\"deviceID\": \"BBBBBBB-2222222\", \"name\": \"nas\"}, {\"deviceID\": \"CCCCCCC-2222222\", \"name\": \"\"}]",
        "HTTP/1.0 403 Forbidden\r\n\r\n",
    ]);
    let app = f.app(&[("SYNCTHING_URL", &url), ("SYNCTHING_API_KEY", "secret")]);
    let names = async || {
        let conflicts = ok(&app, "/api/conflicts").await;
        let name = |c: &Value| (c["path"].as_str().unwrap().to_owned(), c["winner"]["name"].clone());
        conflicts["conflicts"].as_array().unwrap().iter().map(name).collect::<std::collections::BTreeMap<_, _>>()
    };
    let expected =
        [("AAAAAAA", json!("Phone")), ("BBBBBBB", json!("nas")), ("CCCCCCC", Value::Null), ("DDDDDDD", Value::Null)];
    let expected = expected.map(|(device, name)| (device.to_owned(), name)).into();
    assert_eq!(names().await, expected);
    assert_eq!(ok(&app, "/api/status").await["problems"], json!([]));

    // Once it no longer answers, the names from before are kept, and the problem is shown.
    send(&app, "post", "/api/scans").await;
    let status = scanned(&app).await;
    let problems = status["problems"].to_string();
    assert!(problems.contains("SYNCTHING_API_KEY") && !problems.contains("secret"), "{problems}");
    assert_eq!(names().await, expected);
    for request in syncthing.join().unwrap() {
        assert!(request.starts_with("GET /rest/config/devices HTTP/1.0\r\n"), "{request}");
        assert!(request.contains("\r\nX-API-Key: secret\r\n"), "{request}");
    }
}

async fn scanned(app: &Router) -> Value {
    loop {
        let status = ok(app, "/api/status").await;
        if status["scanning"] == false {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn files_are_shown_while_syncthing_starts() {
    let f = Fixture::new();
    f.file("n/.stfolder/marker", "", 1).file("n/a.sync-conflict-20260101-000000-AAAAAAA.md", "x", 1);
    // Closes the first connection without an answer. The next one waits for `ready`.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (ready, wait) = std::sync::mpsc::channel::<()>();
    let syncthing = std::thread::spawn(move || {
        drop(listener.accept().unwrap());
        wait.recv().unwrap();
        answer(&listener, "HTTP/1.0 200 OK\r\n\r\n[{\"deviceID\": \"AAAAAAA-2222222\", \"name\": \"Phone\"}]");
        wait.recv().unwrap();
        answer(&listener, "HTTP/1.0 200 OK\r\n\r\n[{\"deviceID\": \"AAAAAAA-2222222\", \"name\": \"Tablet\"}]");
    });
    let store = f.store(&[("SYNCTHING_URL", &url), ("SYNCTHING_API_KEY", "secret")]);
    let scan = store.start_scan(true).unwrap();
    let scan = std::thread::spawn(move || scan.run());
    let app = http::router(store);
    let status = loop {
        let status = ok(&app, "/api/status").await;
        if !status["scanned"].is_null() {
            break status;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!((&status["scanning"], &status["problems"]), (&json!(true), &json!([])));
    let name = async || ok(&app, "/api/conflicts").await["conflicts"][0]["winner"]["name"].clone();
    assert_eq!(name().await, Value::Null);

    ready.send(()).unwrap();
    // The page loads its lists again when this number changes.
    assert_ne!(scanned(&app).await["scan"], status["scan"]);
    assert_eq!(name().await, "Phone");

    // Later scans do not wait for it either, and keep the names meanwhile.
    f.file("n/new.md", "x", 1);
    send(&app, "post", "/api/scans").await;
    while ok(&app, "/api/files?q=new.md").await["files"] == json!([]) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(ok(&app, "/api/status").await["scanning"], true);
    assert_eq!(name().await, "Phone");
    ready.send(()).unwrap();
    scanned(&app).await;
    assert_eq!(name().await, "Tablet");
    syncthing.join().unwrap();
    scan.join().unwrap();
}

#[tokio::test]
async fn syncthing_is_not_asked_without_a_conflict() {
    let f = Fixture::new();
    f.file("n/.stfolder/marker", "", 1).file("n/a.md", "x", 1);
    // Nothing listens there, so asking would be reported as a problem.
    let app = f.app(&[("SYNCTHING_URL", "http://127.0.0.1:1"), ("SYNCTHING_API_KEY", "secret")]);
    assert_eq!(ok(&app, "/api/status").await["problems"], json!([]));
    f.file("n/a.sync-conflict-20260101-000000-AAAAAAA.md", "x", 1);
    let (url, _syncthing) = fake_syncthing(vec!["HTTP/1.0 403 Forbidden\r\n\r\n"]);
    let app = f.app(&[("SYNCTHING_URL", &url), ("SYNCTHING_API_KEY", "secret")]);
    assert_eq!(ok(&app, "/api/status").await["problems"].as_array().unwrap().len(), 1);
    assert_eq!(ok(&app, "/api/conflicts").await["conflicts"][0]["winner"], json!({"id": "AAAAAAA", "name": null}));
}

#[tokio::test]
async fn conflict_copies_never_lead_out_of_the_folder() {
    let f = Fixture::new();
    f.file("secret/key.txt", "x", 1).file("n/a.md", "x", 1).file("n/.stfolder/marker", "", 1);
    let link = f.0.join("n/key.sync-conflict-20260101-000000-AAAAAAA.txt");
    std::os::unix::fs::symlink(f.0.join("secret/key.txt"), link).unwrap();
    f.file("secret/b.sync-conflict-20260101-000000-AAAAAAA.md", "x", 1);
    let app = f.app(&[]);
    assert_eq!(ok(&app, "/api/conflicts").await["conflicts"], json!([]));
    for path in ["key.txt", "../secret/b.md", "x/../../secret/b.md", ""] {
        let uri = format!("/api/content?folder=n&path={path}&version=conflict-20260101-000000-AAAAAAA");
        assert_eq!(get(&app, &uri).await.0, StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn trash_can_files_have_one_version_with_unknown_write_time() {
    let f = Fixture::new();
    f.file("t/.stversions/sub/a~b.txt", "x", 500);
    let body = ok(&f.app(&[]), "/api/versions?folder=t&path=sub/a~b.txt").await;
    assert_eq!(body["state"], "deleted");
    assert_eq!(body["versions"], json!([{"id": "trash", "replaced": 500, "written": null, "size": 1}]));
}

#[tokio::test]
async fn time_zone_is_applied_to_tags() {
    let f = Fixture::new();
    f.file("n/.stversions/a~20260715-120000.md", "x", 1);
    let app = f.app(&[("TZ", "Europe/Berlin")]);
    assert_eq!(ok(&app, "/api/versions?folder=n&path=a.md").await["versions"][0]["replaced"], 1_784_109_600);
}

#[tokio::test]
async fn discovers_folders_and_reports_problems() {
    let f = Fixture::new();
    f.file("one/.stversions/a~20260101-000000", "x", 1)
        .file("deep/two/.stfolder/marker", "", 1)
        .file("1/2/3/too-deep/.stversions/a", "x", 1)
        .file("plain/readme", "x", 1)
        .file("live/b.txt", "x", 1)
        .file("elsewhere/b~20260101-000000.txt", "x", 1);
    let body = ok(&f.app(&[]), "/api/status").await;
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(column(&body["folders"], "name"), ["deep/two", "one"]);
    assert_eq!(column(&body["folders"], "versions"), [0, 1]);

    let dirs = "Main=$DIR/one,Docs=$DIR/live|$DIR/elsewhere,$DIR/one,$DIR/plain,$DIR/missing";
    let body = ok(&f.app(&[("SCAN_DIRS", dirs)]), "/api/status").await;
    assert_eq!(column(&body["folders"], "name"), ["Main", "Docs"]);
    let problems = body["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].as_str().unwrap().starts_with("No Syncthing folders found"));
    assert!(problems[1].as_str().unwrap().contains("does not exist"));
}

#[tokio::test]
async fn warns_when_versions_are_in_the_future() {
    let f = Fixture::new();
    f.file("n/.stversions/a~29990101-000000.md", "x", 1);
    let body = ok(&f.app(&[]), "/api/status").await;
    assert!(body["problems"][0].as_str().unwrap().contains("TZ is UTC"));
}

#[tokio::test]
async fn recent_pages_cover_every_event_once_even_within_one_second() {
    let f = Fixture::new();
    for i in 0..7 {
        f.file(&format!("n/.stversions/f{i}~20260101-000000.md"), "x", 1);
        f.file(&format!("n/.stversions/f{i}~20260101-00000{i}.txt"), "x", 1);
    }
    f.file("n/f0.md", "alive", 1).file("n/new.md", "x", 1).file("n/new.txt", "x", 1);
    let app = f.app(&[]);
    for limit in [1, 2, 3, 7, 50] {
        let (mut seen, mut before) = (Vec::new(), String::new());
        loop {
            let page = ok(&app, &format!("/api/changes?limit={limit}&cursor={before}")).await;
            for item in page["items"].as_array().unwrap() {
                seen.push((-item["time"].as_i64().unwrap(), item["path"].as_str().unwrap().to_owned()));
            }
            match page["next"].as_str() {
                Some(next) => before = next.to_owned(),
                None => break,
            }
        }
        assert_eq!(seen.len(), 16, "limit {limit}");
        assert!(seen.is_sorted(), "limit {limit}: {seen:?}");
        seen.dedup();
        assert_eq!(seen.len(), 16, "limit {limit}");
    }
}

#[tokio::test]
async fn recent_tells_changes_from_deletions() {
    let f = Fixture::new();
    f.file("n/live.md", "x", 9)
        .file("n/.stversions/live~20260101-000003.md", "x", 1)
        .file("n/.stversions/gone~20260101-000002.md", "x", 1)
        .file("n/.stversions/gone~20260101-000001.md", "x", 1);
    let app = f.app(&[]);
    let body = ok(&app, "/api/changes").await;
    assert_eq!(column(&body["items"], "kind"), ["changed", "deleted", "changed"]);
    assert_eq!(body["next"], Value::Null);
}

#[tokio::test]
async fn files_without_versions_are_added() {
    let f = Fixture::new();
    f.file("n/dir/new.md", "hello", 1000)
        .file("n/changed.md", "x", 9)
        .file("n/.stversions/changed~20260101-000000.md", "x", 1)
        .file("n/.stversions/dir/gone~20260101-000000.md", "x", 1)
        // Syncthing's own files, also in a folder within the folder.
        .file("n/.stfolder/marker", "", 1)
        .file("n/.stignore", "", 1)
        .file("n/.syncthing.new.md.tmp", "", 1)
        .file("n/dir/~syncthing~new.md.tmp", "", 1)
        .file("n/dir/.stversions/old.md", "", 1);
    std::os::unix::fs::symlink(f.0.join("n/dir"), f.0.join("n/link")).unwrap();
    let created = files::created(&f.0.join("n/dir/new.md")).unwrap();
    let app = f.app(&[]);

    let folder = &ok(&app, "/api/status").await["folders"][0];
    assert_eq!((&folder["files"], &folder["versions"], &folder["skipped"]), (&json!(3), &json!(2), &json!(0)));

    let recent = ok(&app, "/api/changes").await;
    let mut items = recent["items"].as_array().unwrap().iter();
    let added = items.find(|i| i["path"] == "dir/new.md").unwrap();
    assert_eq!(
        added,
        &json!({"folder": "n", "path": "dir/new.md", "kind": "added", "time": created, "from": null, "to": "live"})
    );
    assert_eq!(recent["items"].as_array().unwrap().len(), 3);

    let tree = ok(&app, "/api/directory?folder=n&deleted=true").await;
    assert_eq!(tree["dirs"], json!([{"name": "dir", "files": 2}]));
    assert_eq!(column(&tree["files"], "path"), ["changed.md"]);
    let dir = ok(&app, "/api/directory?folder=n&path=dir&deleted=true").await;
    assert_eq!(column(&dir["files"], "state"), ["deleted", "live"]);
    assert_eq!((&dir["files"][1]["versions"], &dir["files"][1]["changed"]), (&json!(0), &json!(created)));
    assert_eq!(column(&ok(&app, "/api/files?q=new").await["files"], "path"), ["dir/new.md"]);

    let history = ok(&app, "/api/versions?folder=n&path=dir/new.md").await;
    assert_eq!((&history["added"], &history["versions"]), (&json!(created), &json!([])));
    assert_eq!(history["live"], json!({"written": 1000, "size": 5}));
    let text = ok(&app, "/api/text?folder=n&path=dir/new.md&version=live").await;
    assert_eq!(text["text"], json!(["hello"]));
}

#[tokio::test]
async fn leaves_out_what_syncthing_ignores() {
    let f = Fixture::new();
    f.file("n/.stignore", "// comment\n\n#include shared/patterns.txt\n!/logs/keep.log\n/logs\n", 1)
        .file("n/shared/patterns.txt", "#escape=|\n.obsidian\n(?d)*.|[x|]\n#include patterns.txt\n", 1)
        .file("n/a.md", "secret", 1)
        .file("n/b.[x]", "secret", 1)
        .file("n/.obsidian/app.json", "secret", 1)
        .file("n/logs/keep.log", "", 1)
        .file("n/logs/old.log", "", 1)
        .file("n/.stversions/a~20240101-120000.md", "", 1)
        .file("n/.stversions/b~20240101-120000.[x]", "", 1)
        .file("n/.stversions/.obsidian/app~20240101-120000.json", "", 1)
        .file("n/.stversions/logs/older~20240101-120000.log", "", 1);
    let app = f.app(&[]);
    assert_eq!(ok(&app, "/api/status").await["problems"], json!([]));
    let recent = ok(&app, "/api/changes").await;
    let mut paths = column(&recent["items"], "path");
    paths.sort_by_key(|path| path.as_str());
    assert_eq!(paths, ["a.md", "logs/keep.log", "shared/patterns.txt"]);
    assert_eq!(column(&ok(&app, "/api/matches?q=secret").await["matches"], "path"), ["a.md"]);
    for v in ["live", "20240101-120000"] {
        let uri = format!("/api/content?folder=n&path=.obsidian/app.json&version={v}");
        assert_eq!(get(&app, &uri).await.0, StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn reports_ignore_patterns_that_cannot_be_used() {
    for (patterns, problem) in [("a\n[b", "line 2 is not valid"), ("a\n#include b", "/b: No such file")] {
        let f = Fixture::new();
        f.file("n/.stignore", patterns, 1).file("n/a", "", 1).file("n/.stversions/a~20240101-120000", "", 1);
        let folder = &ok(&f.app(&[]), "/api/status").await["folders"][0];
        assert!(folder["error"].as_str().unwrap().contains(problem), "{folder}");
        assert_eq!(folder["files"], 1);
    }
}

#[tokio::test]
async fn versions_kept_inside_the_folder_are_not_listed_as_files() {
    let f = Fixture::new();
    f.file("n/a.md", "x", 1).file("n/old/a~20260101-000000.md", "x", 1);
    let app = f.app(&[("SCAN_DIRS", "N=$DIR/n|$DIR/n/old")]);
    let tree = ok(&app, "/api/directory?folder=N").await;
    assert_eq!((&tree["dirs"], column(&tree["files"], "versions")), (&json!([]), vec![&json!(1)]));
}

#[tokio::test]
async fn unmounted_live_folder_is_not_reported_as_deleted() {
    let f = Fixture::new();
    f.file("versions/a~20260101-000000.md", "x", 1);
    let app = f.app(&[("SCAN_DIRS", "N=$DIR/not-mounted|$DIR/versions")]);
    assert_eq!(ok(&app, "/api/changes").await["items"][0]["kind"], "unknown");
}

#[tokio::test]
async fn tree_lists_one_level() {
    let f = Fixture::new();
    // `a`, `a-b` and `a/` sort around the slash, which is easy to get wrong.
    f.file("n/.stversions/a~20260101-000000", "x", 1)
        .file("n/.stversions/a-b/x~20260101-000000.md", "x", 1)
        .file("n/.stversions/a/x~20260101-000000.md", "x", 1)
        .file("n/.stversions/a/x~20260101-000001.md", "x", 1)
        .file("n/.stversions/a/sub/y~20260101-000000.md", "x", 1)
        .file("n/.stversions/a0~20260101-000000", "x", 1);
    let app = f.app(&[]);
    let root = ok(&app, "/api/directory?folder=n&deleted=true").await;
    assert_eq!(root["dirs"], json!([{"name": "a-b", "files": 1}, {"name": "a", "files": 2}]));
    assert_eq!(column(&root["files"], "path"), ["a", "a0"]);
    let sub = ok(&app, "/api/directory?folder=n&path=a&deleted=true").await;
    assert_eq!(sub["dirs"], json!([{"name": "sub", "files": 1}]));
    assert_eq!(sub["files"][0]["path"], "a/x.md");
    assert_eq!(sub["files"][0]["versions"], 2);
}

#[tokio::test]
async fn tree_leaves_out_deleted_files_unless_asked() {
    let f = Fixture::new();
    f.file("n/here", "x", 1)
        .file("n/a/here", "x", 1)
        .file("n/.stversions/gone~20260101-000000", "x", 1)
        .file("n/.stversions/here~20260101-000000", "x", 1)
        .file("n/.stversions/a/gone~20260101-000000", "x", 1)
        .file("n/.stversions/b/gone~20260101-000000", "x", 1);
    let app = f.app(&[]);
    let tree = ok(&app, "/api/directory?folder=n").await;
    assert_eq!(tree["dirs"], json!([{"name": "a", "files": 1}]));
    assert_eq!(column(&tree["files"], "path"), ["here"]);
    let tree = ok(&app, "/api/directory?folder=n&deleted=true").await;
    assert_eq!(tree["dirs"], json!([{"name": "a", "files": 2}, {"name": "b", "files": 1}]));
    assert_eq!(column(&tree["files"], "path"), ["gone", "here"]);

    // Without the synced folder, nothing is known to be deleted.
    let app = f.app(&[("SCAN_DIRS", "n=$DIR/missing|$DIR/n/.stversions")]);
    assert_eq!(column(&ok(&app, "/api/directory?folder=n").await["files"], "path"), ["gone", "here"]);
}

#[tokio::test]
async fn search_ignores_case_and_prefers_file_names() {
    let f = Fixture::new();
    f.file("n/.stversions/Crème/budget~20260101-000000.md", "x", 1)
        .file("n/.stversions/z/CRÈME 2026~20260101-000000.md", "x", 1)
        .file("n/.stversions/other~20260101-000000.md", "x", 1);
    let app = f.app(&[]);
    let find = async |q: &str| {
        let body = ok(&app, &format!("/api/files?q={q}")).await;
        column(&body["files"], "path").iter().map(|p| p.as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    let word = "cr%C3%A8me"; // crème
    assert_eq!(find(word).await, ["z/CRÈME 2026.md", "Crème/budget.md"]);
    assert_eq!(find(&format!("{word}%20BUDGET")).await, ["Crème/budget.md"]);
    assert_eq!(find("%20").await, Vec::<String>::new());
}

#[tokio::test]
async fn searches_inside_text_files() {
    let f = Fixture::new();
    f.file("a/notes.md", "one\nOat Milk\n", 3)
        .file("a/.stversions/notes~20260101-000002.md", "milk\nand eggs", 1)
        .file("a/.stversions/notes~20260101-000001.md", "eggs", 1)
        .file("a/.stversions/notes~20260101-000000.md", b"\0eggs and bacon", 1)
        .file("a/utf16.txt", b"\xFF\xFEm\0i\0l\0k\0", 1)
        .file("a/image.png", b"\x89PNG\0milk", 1)
        .file("a/large.txt", format!("milk{}", " ".repeat(100)), 1)
        .file("b/.stversions/gone~20260101-000001.md", "no\nno\nmilk", 1)
        .file("b/.stversions/gone~20260101-000000.md", "milk", 1)
        .file("b/milk.md", "only in the name", 1);
    let app = f.app(&[("MAX_DIFF_BYTES", "100")]);
    let body = ok(&app, "/api/matches?q=MILK").await;
    assert_eq!(
        body["matches"],
        json!([
            {"folder": "a", "path": "notes.md", "state": "live", "conflict": false, "version": "live", "line": 2, "text": "Oat Milk"},
            {"folder": "a", "path": "utf16.txt", "state": "live", "conflict": false, "version": "live", "line": 1, "text": "milk"},
            {"folder": "b", "path": "gone.md", "state": "deleted", "conflict": false, "version": "20260101-000001", "line": 3, "text": "milk"},
        ])
    );
    assert_eq!((&body["searched"], &body["total"], &body["next"]), (&json!(6), &json!(6), &Value::Null));

    // What was removed since is found in the newest version that still had it.
    let body = ok(&app, "/api/matches?q=eggs").await;
    assert_eq!(
        body["matches"],
        json!([{"folder": "a", "path": "notes.md", "state": "live", "conflict": false, "version": "20260101-000002", "line": 2, "text": "and eggs"}])
    );
    assert_eq!(ok(&app, "/api/matches?q=bacon").await["matches"], json!([]), "not a text");

    // Continues after a file, also if that file is gone.
    for after in ["0:notes.md", "0:notes.mdx"] {
        let body = ok(&app, &format!("/api/matches?q=milk&cursor={after}")).await;
        assert_eq!(column(&body["matches"], "path"), ["utf16.txt", "gone.md"], "{after}");
        assert_eq!((&body["searched"], &body["total"]), (&json!(6), &json!(6)), "{after}");
    }
    let body = ok(&app, "/api/matches?q=milk&folder=b").await;
    assert_eq!((column(&body["matches"], "path"), &body["total"]), (vec![&json!("gone.md")], &json!(2)));
    assert_eq!(ok(&app, "/api/matches?q=%20").await["total"], 0);
    assert_eq!(get(&app, "/api/matches?q=x&cursor=junk").await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn text_search_continues_where_a_portion_ended() {
    let f = Fixture::new();
    for i in 0..130 {
        f.file(&format!("{}/{i:03}.md", if i < 70 { "a" } else { "b" }), "x", 1);
    }
    f.file("a/.stfolder/marker", "", 1).file("b/.stfolder/marker", "", 1);
    let app = f.app(&[]);
    let (mut paths, mut after) = (Vec::new(), String::new());
    loop {
        let body = ok(&app, &format!("/api/matches?q=x&cursor={after}")).await;
        paths.extend(column(&body["matches"], "path").iter().map(|p| p.as_str().unwrap().to_owned()));
        assert_eq!((&body["searched"], &body["total"]), (&json!(paths.len()), &json!(130)));
        match body["next"].as_str() {
            Some(next) => after = next.to_owned(),
            None => break,
        }
    }
    assert!(!after.is_empty(), "it took more than one portion");
    assert_eq!(paths, (0..130).map(|i| format!("{i:03}.md")).collect::<Vec<_>>());
}

#[tokio::test]
async fn never_leaves_the_version_directory() {
    let f = Fixture::new();
    f.file("secret/key.txt", "x", 1).file("n/.stversions/a~20260101-000000.md", "x", 1);
    std::os::unix::fs::symlink(f.0.join("secret"), f.0.join("n/.stversions/link")).unwrap();
    std::os::unix::fs::symlink(f.0.join("secret/key.txt"), f.0.join("n/.stversions/key.txt")).unwrap();
    let app = f.app(&[]);
    assert_eq!(ok(&app, "/api/status").await["folders"][0]["files"], 1);
    for path in ["../secret/key.txt", "link/key.txt", "key.txt", "/etc/passwd", ""] {
        let (status, _) = get(&app, &format!("/api/versions?folder=n&path={path}")).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
    let tree = ok(&app, "/api/directory?folder=n&path=../secret").await;
    assert_eq!((&tree["dirs"], &tree["files"]), (&json!([]), &json!([])));
}

#[tokio::test]
async fn reports_an_unreadable_version_directory() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    f.file("n/.stversions/a~20260101-000000.md", "x", 1);
    let dir: &Path = &f.0.join("n/.stversions");
    fs::set_permissions(dir, fs::Permissions::from_mode(0o000)).unwrap();
    let is_root = fs::read_dir(dir).is_ok();
    let body = ok(&f.app(&[]), "/api/status").await;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    if !is_root {
        assert!(body["folders"][0]["error"].as_str().unwrap().contains("same user as Syncthing"));
    }
}

#[tokio::test]
async fn rejects_bad_requests() {
    let f = Fixture::new();
    f.file("n/.stversions/a~20260101-000000.md", "x", 1);
    let app = f.app(&[("ALLOWED_HOSTS", "nas.local")]);
    let status = async |host: &str, uri: &str| {
        let request = Request::get(uri).header("host", host).body(Body::empty()).unwrap();
        app.clone().oneshot(request).await.unwrap().status().as_u16()
    };
    assert_eq!(status("nas.local:8080", "/api/status").await, 200);
    assert_eq!(status("NAS.local", "/").await, 200);
    assert_eq!(status("evil.example", "/api/status").await, 403);
    assert_eq!(status("evil.example", "/").await, 403);
    assert_eq!(status("evil.example", "/healthz").await, 200);
    for always in ["localhost:8080", "127.0.0.1:8080", "[::1]:8080", "192.168.1.5"] {
        assert_eq!(status(always, "/api/status").await, 200, "{always}");
    }
    assert_eq!(status("nas.local", "/api/changes?cursor=junk").await, 400);
    assert_eq!(status("nas.local", "/api/changes?folder=nope").await, 404);
    assert_eq!(status("nas.local", "/api/nope").await, 404);
    assert_eq!(status("nas.local", "/nope").await, 404);
}

#[tokio::test]
async fn sends_security_and_cache_headers() {
    let f = Fixture::new();
    let app = f.app(&[]);
    for (uri, cache) in [("/", "no-cache"), ("/api/status", "no-store")] {
        let response = app.clone().oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.headers()["cache-control"], cache, "{uri}");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert!(response.headers()["content-security-policy"].to_str().unwrap().starts_with("default-src 'self'"));
    }
}

#[tokio::test]
async fn compares_versions_as_text() {
    let f = Fixture::new();
    f.file("n/a.md", "one\r\n2\r\n", 3).file("n/.stversions/a~20260101-000002.md", "one\ntwo", 2).file(
        "n/.stversions/a~20260101-000001.md",
        "one\n",
        1,
    );
    let app = f.app(&[]);
    let url = "/api/diff?folder=n&path=a.md";
    let info = |line_endings: &str, final_newline: bool| json!({"encoding": "UTF-8", "line_endings": line_endings, "final_newline": final_newline});
    assert_eq!(
        ok(&app, &format!("{url}&from=20260101-000002&to=live")).await,
        json!({
            "kind": "text", "identical": false, "from": info("LF", false), "to": info("CRLF", true),
            "limit": null, "added": 1, "removed": 1, "lines": 2, "truncated": false, "unchanged_fits": true,
            "hunks": [{"from": 1, "to": 1, "rows": [[" ", "one"], ["-", "two"], ["+", "2"]]}],
        })
    );
    let whole = ok(&app, &format!("{url}&from=20260101-000001&to=20260101-000001&unchanged=true")).await;
    assert_eq!((&whole["identical"], &whole["hunks"][0]["rows"]), (&json!(true), &json!([[" ", "one"]])));
    // Any order is allowed.
    let back = ok(&app, &format!("{url}&from=live&to=20260101-000001")).await;
    assert_eq!((&back["added"], &back["removed"]), (&json!(0), &json!(1)));

    for bad in ["&from=20260101-000009&to=live", "&from=live&to=trash", "&from=../x&to=live", "&from=&to=live"] {
        assert_eq!(get(&app, &format!("{url}{bad}")).await.0, StatusCode::NOT_FOUND, "{bad}");
    }
}

#[tokio::test]
async fn returns_the_text_of_one_version() {
    let f = Fixture::new();
    let long: String = "x\n".repeat(6000);
    f.file("n/a.md", "one\r\ntwo", 3).file("n/empty.md", "", 1).file("n/long.md", long, 1).file(
        "n/.stversions/b~20260101-000001.png",
        b"\x89PNG\0",
        1,
    );
    let app = f.app(&[]);
    let text = async |rest: &str| ok(&app, &format!("/api/text?folder=n&path={rest}")).await;
    let info = json!({"encoding": "UTF-8", "line_endings": "CRLF", "final_newline": false});
    assert_eq!(
        text("a.md&version=live").await,
        json!({"kind": "text", "info": info, "limit": null, "lines": 2, "first": 1, "text": ["one", "two"]})
    );
    assert_eq!(text("empty.md&version=live").await["text"], json!([]));
    assert_eq!(text("b.png&version=20260101-000001").await, json!({"kind": "binary"}));
    let part = text("long.md&version=live&line=5999").await;
    assert_eq!((&part["lines"], &part["first"]), (&json!(6000), &json!(1001)));
    assert_eq!(get(&app, "/api/text?folder=n&path=a.md&version=trash").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn does_not_compare_binary_or_large_files_as_text() {
    let f = Fixture::new();
    f.file("n/a.png", b"\x89PNG\0new", 3)
        .file("n/.stversions/a~20260101-000001.png", b"\x89PNG\0old", 1)
        .file("n/b.txt", "x".repeat(101), 3)
        .file("n/.stversions/b~20260101-000001.txt", "x", 1)
        .file("n/c.txt", "y".repeat(100), 3)
        .file("n/.stversions/c~20260101-000001.txt", "y".repeat(100), 1);
    let app = f.app(&[("MAX_DIFF_BYTES", "100")]);
    let diff =
        async |path: &str| ok(&app, &format!("/api/diff?folder=n&path={path}&from=20260101-000001&to=live")).await;
    assert_eq!(diff("a.png").await, json!({"kind": "binary", "identical": false}));
    assert_eq!(diff("b.txt").await, json!({"kind": "too_large", "limit": 100}));
    assert_eq!(diff("c.txt").await["identical"], true);
}

#[tokio::test]
async fn compares_the_first_part_of_large_files() {
    let f = Fixture::new();
    let lines = (10..40).map(|i| format!("line {i}\n")).collect::<Vec<_>>().concat();
    let text = |first: &str, last: &str| format!("{first}{lines}{last}\n");
    f.file("n/a.txt", text("new line\n", "changed"), 3)
        .file("n/.stversions/a~20260101-000001.txt", text("", "last"), 1)
        .file("n/b.txt", "a line\n".repeat(200), 3)
        .file("n/.stversions/b~20260101-000001.txt", "a line\n", 1)
        .file("n/c.png", format!("\0PNG\n{}", "x".repeat(200)), 3)
        .file("n/.stversions/c~20260101-000001.png", "\0PNG\n", 1);
    let app = f.app(&[("MAX_DIFF_BYTES", "100")]);
    let diff = async |rest: &str| ok(&app, &format!("/api/diff?folder=n&{rest}&from=20260101-000001&to=live")).await;
    let counts = |d: &Value| [d["limit"].clone(), d["added"].clone(), d["removed"].clone(), d["identical"].clone()];

    let part = diff("path=a.txt").await;
    assert_eq!(counts(&part), [json!(100), json!(1), json!(0), json!(false)]);
    let all = diff("path=a.txt&large=true").await;
    assert_eq!(counts(&all), [Value::Null, json!(2), json!(1), json!(false)]);

    // Even that has a limit.
    let all = diff("path=b.txt&large=true").await;
    assert_eq!((&all["limit"], &all["lines"]), (&json!(1000), &json!(142)));
    let too_large = json!({"kind": "too_large", "limit": 100});
    assert_eq!(diff("path=c.png").await, too_large);

    let text = async |path: &str| ok(&app, &format!("/api/text?folder=n&path={path}&version=live")).await;
    let part = text("b.txt").await;
    assert_eq!((&part["limit"], &part["lines"]), (&json!(100), &json!(14)));
    assert_eq!(text("c.png").await, too_large);
}

#[tokio::test]
async fn downloads_any_version_as_an_attachment() {
    let f = Fixture::new();
    let page = "<script>alert(1)</script>";
    f.file("n/Crème 1.html", page, 3)
        .file("n/.stversions/Crème 1~20260101-000002.html", "new style", 2)
        .file("n/.stversions/Crème 1.html~20260101-000001", "old style", 1)
        .file("n/.stversions/plain.txt", "trash", 1);
    let app = f.app(&[]);
    let name = "Cr%C3%A8me%201";
    for (path, v, content, file_name) in [
        (format!("{name}.html"), "live", page, format!("{name}.html")),
        (format!("{name}.html"), "20260101-000002", "new style", format!("{name}~20260101-000002.html")),
        (format!("{name}.html"), "20260101-000001", "old style", format!("{name}~20260101-000001.html")),
        ("plain.txt".into(), "trash", "trash", "plain.txt".into()),
    ] {
        let request =
            Request::get(format!("/api/content?folder=n&path={path}&version={v}")).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{v}");
        let header = |name: &str| response.headers()[name].to_str().unwrap().to_owned();
        assert_eq!(header("content-type"), "application/octet-stream");
        assert_eq!(header("content-disposition"), format!("attachment; filename*=UTF-8''{file_name}"));
        assert_eq!(header("content-security-policy"), "default-src 'none'; sandbox");
        assert_eq!(header("x-content-type-options"), "nosniff");
        assert_eq!(header("content-length"), content.len().to_string());
        assert_eq!(to_bytes(response.into_body(), usize::MAX).await.unwrap(), content);
    }
}

#[tokio::test]
async fn never_reads_through_symlinks() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    f.file("secret/key.txt", "secret", 1).file("n/.stversions/dir/key~20260101-000000.txt", "x", 1).file(
        "n/.stversions/key~20260101-000000.txt",
        "x",
        1,
    );
    let app = f.app(&[]);
    // A device replaces a directory and a file by links that lead elsewhere.
    symlink(f.0.join("secret"), f.0.join("n/dir")).unwrap();
    symlink(f.0.join("secret/key.txt"), f.0.join("n/key.txt")).unwrap();
    fs::rename(f.0.join("n/.stversions/dir"), f.0.join("n/.stversions/moved")).unwrap();
    symlink(f.0.join("secret"), f.0.join("n/.stversions/dir")).unwrap();
    for path in ["dir/key.txt", "key.txt"] {
        assert_eq!(ok(&app, &format!("/api/versions?folder=n&path={path}")).await["state"], "deleted", "{path}");
        for uri in [
            format!("/api/content?folder=n&path={path}&version=live"),
            format!("/api/text?folder=n&path={path}&version=live"),
        ] {
            assert_eq!(get(&app, &uri).await.0, StatusCode::NOT_FOUND, "{uri}");
        }
    }
    let version = "/api/content?folder=n&path=dir/key.txt&version=20260101-000000";
    assert_eq!(get(&app, version).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn recent_items_name_the_version_that_followed() {
    let f = Fixture::new();
    f.file("n/a.md", "x", 9)
        .file("n/.stversions/a~20260101-000003.md", "x", 1)
        .file("n/.stversions/a~20260101-000001.md", "x", 1)
        .file("n/.stversions/gone~20260101-000002.md", "x", 1);
    let body = ok(&f.app(&[]), "/api/changes").await;
    assert_eq!(column(&body["items"], "to"), [&json!("live"), &Value::Null, &json!("20260101-000003")]);
}

#[tokio::test]
async fn host_names_must_be_allowed_unless_opened_to_all() {
    let f = Fixture::new();
    for (hosts, name, expected) in [("", "nas.local", 403), ("*", "nas.local", 200), ("", "localhost", 200)] {
        let request = Request::get("/api/status").header("host", name).body(Body::empty()).unwrap();
        let response = f.app(&[("ALLOWED_HOSTS", hosts)]).oneshot(request).await.unwrap();
        assert_eq!(response.status().as_u16(), expected, "{hosts:?} {name}");
    }
}

#[tokio::test]
async fn reports_wrong_paths_of_separate_version_directories() {
    let f = Fixture::new();
    f.file("versions/a~20260101-000000.md", "x", 1);
    fs::create_dir(f.0.join("empty")).unwrap();
    let app = f.app(&[("SCAN_DIRS", "A=$DIR/empty|$DIR/typo,B=$DIR/empty|$DIR/versions,$DIR/x,$DIR/x")]);
    let body = ok(&app, "/api/status").await;
    assert_eq!(column(&body["folders"], "name"), ["B"]);
    let problems: Vec<_> = body["problems"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].contains("typo: it does not exist"));
    assert!(problems[1].contains("Cannot see any files in"));
    // An empty mount says nothing about whether files were deleted.
    assert_eq!(ok(&app, "/api/changes").await["items"][0]["kind"], "unknown");
}

#[tokio::test]
async fn reports_directories_that_cannot_be_searched() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    f.file("ok/.stversions/a~20260101-000000.md", "x", 1).file("private/.stversions/a", "x", 1).file(
        "lost+found/x",
        "",
        1,
    );
    let set = |mode| {
        for name in ["private", "lost+found"] {
            fs::set_permissions(f.0.join(name), fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    set(0o000);
    let is_root = fs::read_dir(f.0.join("private")).is_ok();
    let body = ok(&f.app(&[]), "/api/status").await;
    set(0o700);
    if !is_root {
        assert_eq!(column(&body["folders"], "name"), ["ok"]);
        assert!(body["problems"][0].as_str().unwrap().starts_with("Cannot look into private in"));
    }
}

#[tokio::test]
async fn lists_a_version_once_when_both_naming_styles_exist() {
    let f = Fixture::new();
    f.file("n/.stversions/a~20260101-000000.txt", "x", 1).file("n/.stversions/a.txt~20260101-000000", "x", 1);
    let body = ok(&f.app(&[]), "/api/versions?folder=n&path=a.txt").await;
    assert_eq!(body["versions"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_abandoned_scan_does_not_block_the_next() {
    let f = Fixture::new();
    let dir = f.0.to_str().unwrap().to_owned();
    let store = Store::new(Config::from_env(&|key| (key == "SCAN_DIRS").then(|| dir.clone())).unwrap());
    let scan = store.start_scan(false).unwrap();
    assert!(store.start_scan(true).is_none());
    drop(scan);
    assert!(!store.is_scanning());
    store.start_scan(false).unwrap().run();
    assert!(store.start_scan(false).is_none(), "the index is fresh");
    assert_eq!(store.snapshot().number, 1);
}

#[tokio::test]
async fn every_specified_endpoint_exists() {
    let f = Fixture::new();
    f.file("n/.stversions/a~20260101-000000.md", "x", 1);
    let app = f.app(&[]);
    for (method, path) in openapi::operations() {
        let (status, body) = send(&app, method, &format!("/api{path}")).await;
        assert_ne!(status, StatusCode::METHOD_NOT_ALLOWED, "{method} {path}");
        assert_ne!(body["error"], "no such endpoint", "{method} {path}");
    }
}

#[tokio::test]
async fn explains_wrong_parameters() {
    let app = Fixture::new().app(&[]);
    for (uri, reason) in [
        ("/api/versions?folder=n", "missing field `path`"),
        ("/api/diff?folder=n&path=a&from=live", "missing field `to`"),
        ("/api/changes?limit=many", "limit: invalid digit"),
        ("/api/changes?cursor=junk", "bad cursor"),
    ] {
        let (status, body) = get(&app, uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert!(body["error"].as_str().unwrap().contains(reason), "{uri}: {body}");
    }
}
