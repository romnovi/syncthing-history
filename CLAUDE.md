# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

A read-only web viewer for Syncthing folders and the old versions in `.stversions`. One Rust binary (`backend/`) scans
the folders, serves a JSON API and embeds the Svelte UI (`ui/`). There is no database, no login, and nothing is ever
written to the user's folders. README.md documents the settings and what the history cannot show.

## Commands

`make help` lists all targets. The container tool is `docker` if installed, otherwise `podman`; override it with
`CONTAINER_TOOL`.

```sh
make sample                      # a sample folder in ./sample, dated relative to now
make dev-backend                 # API on 127.0.0.1:8080, reading ./sample
make dev-ui                      # Vite with live reload, proxies /api to the backend (second terminal)
make check                       # regenerates the API client, then rustfmt, clippy -D warnings, svelte-check
make test                        # cargo test and vitest
make e2e                         # builds the image, runs Playwright against it
make contract                    # builds the image, compares the viewer with real Syncthing containers
make demo                        # builds the image, records the static demo into demo/dist
```

Single tests:

```sh
cd backend && cargo test --test api tree_lists_one_level                  # one API test
cd backend && cargo test --lib versions::tests                            # unit tests of one module
cd ui && pnpm test src/lib/diff.test.ts                                   # one file; add -t "name" for one test
cd tests/e2e && pnpm test --project desktop -g "browsed by directory"     # projects: desktop, phone
```

Run directly like this, the browser tests use the existing `syncthing-history:latest` image, so run `make image` first
after a change. Set `BASE_URL` to test a server that is already running instead, on fresh sample data made with
`node tests/fixtures/make.mjs <directory> --all`.

## Changing the API

`openapi.yaml` is the contract, and changes start there:

1. Edit `openapi.yaml`, then run `make client`. It generates `ui/src/lib/client.ts`, which is committed and never edited
   by hand. CI does not regenerate it, so a stale client goes unnoticed there.
2. Change the handlers and response types in `backend/src/http.rs`. The type names match the schemas.
3. `backend/tests/api.rs` sends every request through a helper that validates status, parameters and body against the
   specification. Fields the specification does not mention fail the test.
4. The demo has no server: `demo/record.mjs` records answers to every request the UI can make, and `ui/src/demo.ts`
   plays them back and implements both searches itself. New endpoints or parameters usually need a change in both.

## Backend

Data flow: `config` → `scan` (`discover` finds folders, `scan` reads each one) → `index` → `store` → `query` / `content`
/ `diff` → `http`.

- **Snapshots.** `store::Store` holds an `Arc<Snapshot>` that each scan replaces as a whole. There is no timer or file
  watcher: requests start a background scan if the index is older than `INDEX_TTL`, and answer from the current one.
  This is deliberate, so that disks can sleep when nobody is looking.
- **Index.** `index::Index` packs all paths into one string and all versions into one vector to keep memory small. Files
  must be pushed in the byte order of their full paths, because lookups, directory listings and cursors use binary
  search. `scan` gets that order by sorting directories as `name/`.
- **Versions.** `versions.rs` converts between names on disk and `Tag`. A tag is local time without a zone, so `TZ` must
  be Syncthing's. The tag says when a version was *replaced*; its mtime says when it was *written*. Trash can versioning
  has no tag, and only the time of replacement is known. The API's version ids are the tag, `trash` or `live`.
- **Conflicts.** `conflicts.rs` recognises Syncthing's conflict copies by name. A copy is an ordinary file in the index,
  and also a version of the file it is a copy of, with the id `conflict-…`. That file may not be in the index: either a
  deletion won and only the copy is left, or Syncthing ignores the file, and then its content must not be served. The
  name says little: its time is local to the device that made it, and its device is the one whose change *won*.
- **Names of devices.** `syncthing.rs` asks Syncthing for them, with a plain HTTP request at the end of a scan that found
  conflicts. It is the only request the server ever sends, and it must stay a read: the API key allows everything.
  The snapshot is published before asking, and again if the names changed. The first scan waits for Syncthing, which
  often starts at the same time.
- **Live files.** The state of each file in an answer is checked on disk per request (`Folder::live`). Only the filter
  that leaves deleted files out of a directory uses what the scan saw. If the synced folder is not visible, the state is
  `Unknown`, never deleted.
- **File access.** Paths from requests are only looked up in the index. Files are opened through `files.rs`, which never
  follows symlinks, since a synced symlink could lead out of the folder.
- **Runtime.** Tokio runs on one thread. Anything that touches the disk goes through `with_snapshot` or `with_files` in
  `http.rs`. Work that holds whole files in memory also takes a permit from `Store::diffs`, at most two at once.
- **Untrusted content.** `/api/content` serves files only as downloads with a sandboxing CSP, never to be displayed as a
  page on this origin. The UI shows pictures from it only in `<img>`, where nothing in them can run. `check_host` blocks
  DNS rebinding.
- **Lints.** Clippy pedantic; `unwrap`, `expect` and `panic` are warnings outside tests, and `make check` and CI fail on
  warnings. Every `#[allow]` needs a `reason`. `unsafe` is forbidden.
- **Embedded UI.** `build.rs` gzips `ui/dist` (or `UI_DIST`) into the binary. Without it, debug builds embed a
  placeholder page and release builds fail.

## UI

Svelte 5 with runes and Vite, no SvelteKit, no component library.

- What is shown is in the URL hash (`lib/route.ts`). Change it with `href()` links or `replaceRoute()` from
  `lib/state.svelte.ts`. Layout and theme are in `localStorage`.
- `resource()` in `lib/state.svelte.ts` loads data, and loads it again when its inputs or the server's index change
  (`status.generation`). The page polls only while a scan is running; an idle page must send no requests.
- Text search is paged by time: the server searches a portion per request, and the UI asks for the next until it is
  done.
- The server's CSP is `default-src 'self'`: no inline scripts or styles and no `data:` URLs. URLs stay relative, so that
  the page works below the path of a reverse proxy.

## Browser tests

- Any script error or console error, including CSP violations, fails the test.
- CI also runs the suite against the static demo with `--grep-invert @server`. The demo has only the `Notes` folder of
  the sample data. Tag a test `@server` if it needs another one, or changes what the server answers.
- Every test runs in both `desktop` and `phone`; on a phone the list and the open file are separate screens.

## Versions and releases

- The Rust version is in `backend/rust-toolchain.toml` and `Containerfile`; change both together. The pnpm version is in
  both `package.json` files, `Containerfile` and `ci.yml`.
- A release is a commit that changes the version in `backend/Cargo.toml` and `Cargo.lock`, then a `v*` tag. The release
  workflow runs no tests, so tag only a commit that passed CI. Pushes to `main` publish the demo to GitHub Pages.
