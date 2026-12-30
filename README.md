# Syncthing history

**See what changed in your Syncthing folders, when, and what was there before.**

Syncthing can keep old versions of your files, but it cannot show you what is in them. This small web page can: as a
timeline, with every change marked, and with a search through all old versions. It is one small program, written in
Rust, that only reads your files and never changes them.

[![CI](https://github.com/romnovi/syncthing-history/actions/workflows/ci.yml/badge.svg)](https://github.com/romnovi/syncthing-history/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/romnovi/syncthing-history)](https://github.com/romnovi/syncthing-history/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

About **1 MB** to download · **6 MB** of memory for 100,000 old versions · Linux on `amd64` and `arm64` · Docker or Podman

**[Try the demo](https://romnovi.github.io/syncthing-history/)** in your browser, with sample data ·
[Where to run it](#where-to-run-it) · [Run it](#run-it) · [Settings](#settings)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/screenshot-dark.png">
  <img src=".github/screenshot.png" alt="Changed files by day on the left, and what changed in one of them on the right">
</picture>

## Where to run it

> [!IMPORTANT]
> Run it on a device where **nobody edits the files**, such as a home server, a NAS or a Raspberry Pi.

Syncthing saves an old version only when a change arrives **from another device**. What you edit on a machine itself is
not saved there. On your laptop, the history would miss all the changes you made on that laptop.

```
laptop ──┐
phone  ──┼── Syncthing ──> home server: only receives changes,
tablet ──┘                 has File Versioning on, runs this viewer
```

On the home server, turn on **File Versioning** in Syncthing for each folder. The setting is not shared between devices,
and without it no old versions are kept. If nothing there should ever change your files, also make the folders
**Receive Only**.

This is not a backup. Syncthing deletes old versions after a while, depending on how you set up File Versioning.

## What it does

- **Timeline.** New, changed and deleted files, newest first, grouped by day, week and month.
- **Compare.** Any two versions of a text file, unified or side by side, with the changed words marked.
- **Search.** By file name, or inside text files and all their old versions.
- **Deleted files.** Find them, read them and download them, as long as Syncthing has a version.
- **Conflicts.** See which files were changed on two devices at once, what differs, and whose change won. To resolve one,
  take over what you need from the copy and delete it on any device.
- **Pictures.** Look at any version, in the formats that your browser knows.
- **Read-only.** No database, no account, and nothing is ever written.
- **Easy on the hardware.** While nobody has the page open, it does not read the disks, so they can sleep. See
  [Performance](#performance).
- **Hardened.** The server has no `unsafe` Rust code of its own. The container has no shell, needs no special rights, and
  comes with a signed record of how it was built from this repository.

**Why is there no Restore button?** The page has no login, so it must not be able to change anything. Your folders are
mounted read-only, and even a bug in the viewer cannot damage them.

## Run it

> [!WARNING]
> There is no login. Anyone who can open the page can read every file in the folders. Keep it on `127.0.0.1`, or put it
> behind a VPN or a reverse proxy with a login.

### Next to the Syncthing you already have

Replace `/srv/syncthing` with the directory that contains your Syncthing folders, then open <http://localhost:8080>:

```sh
docker run -d --name syncthing-history \
  --read-only --cap-drop ALL \
  --user 1000:1000 \
  -e SCAN_DIRS=/data \
  -e TZ=Europe/London \
  -v /srv/syncthing:/data:ro \
  -p 127.0.0.1:8080:8080 \
  ghcr.io/romnovi/syncthing-history
```

Or the same with Compose:

```yaml
services:
  syncthing-history:
    image: ghcr.io/romnovi/syncthing-history
    restart: unless-stopped
    read_only: true
    cap_drop: [ALL]
    user: "1000:1000" # the user Syncthing runs as
    environment:
      SCAN_DIRS: /data
      TZ: Europe/London # Syncthing's time zone
    volumes:
      - /srv/syncthing:/data:ro # the directory with your Syncthing folders
    ports:
      - "127.0.0.1:8080:8080" # only this machine can open it
```

If that is a server, run `ssh -L 8080:localhost:8080 your-server` on your own computer. While it is connected, the page
is at <http://localhost:8080> there too.

Three things to get right:

- **User.** Use the UID:GID Syncthing runs as, or the version directories cannot be read. Rootless Podman also needs
  `--userns=keep-id`.
- **TZ.** Use Syncthing's time zone. Version names contain local time without a zone.
- **Name.** The page opens by IP address or as `localhost`. To use another name, such as `nas.local` or the one of your
  reverse proxy, add it to `ALLOWED_HOSTS`. This stops other web sites from reading your files through your browser.

The commands use `docker`, but nothing here depends on it: with Podman, write `podman` instead.

### Together with a new Syncthing

[compose.yaml](compose.yaml) runs both. They use the volume `syncthing-data`, which the viewer can only read. To use a
directory instead, set `SYNCTHING_DATA` to its path. The viewer is built from source.

```sh
docker compose up -d --build
```

1. Open Syncthing at <http://localhost:18384>, and add your device and a folder.
2. Turn on **File Versioning** for that folder.
3. Open the viewer at <http://localhost:18485>.

### With sample data

Needs a container tool with Compose, Node and Make. Then open <http://localhost:18485>:

```sh
make run
```

## Settings

| Variable | Default | Meaning |
|---|---|---|
| `SCAN_DIRS` | required | Where to look, comma separated. See below |
| `TZ` | `UTC` | Syncthing's time zone |
| `LISTEN` | `0.0.0.0:8080` | Address inside the container |
| `SCAN_DEPTH` | `3` | How many levels below each directory to look for Syncthing folders |
| `INDEX_TTL` | `60` | Seconds before opening the page triggers a new scan, at least 1 |
| `MAX_DIFF_BYTES` | `2097152` | Of larger files only the first part is compared, up to this size. "Compare all" uses up to ten times as much. Larger files are not searched |
| `ALLOWED_HOSTS` | none | Host names the page may be opened with, comma separated. `*` allows any |
| `SYNCTHING_API_KEY` | none | Lets the viewer ask Syncthing for the names of your devices. See below |
| `SYNCTHING_URL` | none | Where Syncthing's own page is, such as `http://syncthing:8384`. Needed with a key. `https` is not supported |

Forms of a `SCAN_DIRS` entry:

```
/data                              find Syncthing folders in here
Notes=/data/notes                  the same, with a display name
Notes=/data/notes|/versions/notes  versions kept in a separate directory
```

A folder inside another Syncthing folder is not found by itself, so list it here too.

### Names of devices

A conflict copy has only the start of a device's ID in its name. To see "Laptop" instead of "device ABCDEFG", give the
viewer Syncthing's API key, which is in Syncthing under **Actions → Settings**. With [compose.yaml](compose.yaml), put
it into a file named `.env` next to it and start the viewer again:

```
SYNCTHING_API_KEY=your-key
```

The viewer only ever sends `GET /rest/config/devices`, and only if there are conflicts. Syncthing has no key with fewer
rights, though: whoever has it can change all of Syncthing's settings. Without it, everything else works the same.

## Performance

Small enough for a Raspberry Pi with a 64-bit system. The image is about 1 MB to download, for `amd64` and `arm64`. When
nobody has the page open, the viewer does not read the disks, so they can sleep.

Measured with 20,000 files and 100,000 saved versions:

| | |
|---|---|
| Memory | 6 MB, and up to 16 MB while comparing large files |
| Scanning all folders | 0.15 seconds |
| Answering a request for a folder, a file's versions or a change | about 1 ms |
| Searching inside all versions | 1 second |

The times are from an Apple M1 Pro. A Raspberry Pi takes longer, above all to scan a hard disk or an SD card.

## What the history cannot show

- Edits made on the machine itself are missing, as Syncthing does not save them there. See
  [Where to run it](#where-to-run-it).
- A file is listed as added while it has no saved versions. After its first change only the change is listed.
- The time a file was added is when it arrived on this machine. If the file system does not keep that, it is the time
  the file was written.
- A renamed or moved file looks like one deleted and one added file.
- Files that Syncthing ignores are left out, by the patterns in the folder's `.stignore`. That includes versions saved
  before a file was ignored.
- When a file is changed on two devices at once, Syncthing keeps the change that lost only as a conflict copy, not in
  `.stversions`. It keeps ten copies per file, or none if the folder's `maxConflicts` is 0. Copies are not listed if
  `.stignore` has a pattern for them, such as `*.sync-conflict-*`. Syncthing records whose change won, but not whose
  change is in the copy.

## Development

```
backend/   Rust server: finds folders, indexes versions, serves the API and the UI
ui/        Svelte app, embedded in the server binary
tests/     sample data, browser tests, a check against real Syncthing
demo/      records a real server's answers, which the demo plays back
```

Run `make sample`, then `make dev-backend` and `make dev-ui` in two terminals. `make help` lists the rest.

To change the API, edit [openapi.yaml](openapi.yaml), run `make client`, and change the server to match. The type
check then finds what to adapt in the UI, and the server's tests fail if its answers differ from the specification.

## License

Not affiliated with the Syncthing project.

[MIT](LICENSE). The container image includes the licenses of the software it is built from, in `/licenses`.
