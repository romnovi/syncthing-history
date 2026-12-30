# syncthing-history

A small, read-only web viewer for your Syncthing folders and the file versions Syncthing keeps in `.stversions`.
It shows what changed and when, like a source control history.

**[Try the demo](https://romnovi.github.io/syncthing-history/)** with sample data. It runs in your browser, without a
server.

![A file's versions on the left and the change between two of them on the right](.github/screenshot.png)

Not affiliated with the Syncthing project.

## What it does

- Finds the Syncthing folders under the directories you mount. A folder inside another Syncthing folder is not
  found by itself; list it in `SCAN_DIRS`.
- Lists new, changed and deleted files, newest first, grouped by day, week and month.
- Lets you browse all files and search them by name, also deleted ones that have saved versions.
- Searches inside text files and all their saved versions instead, if you tick a box.
- Leaves out the files Syncthing ignores, by the patterns in the folder's `.stignore`. That includes versions saved
  before a file was ignored.
- Shows a file's versions: when each was written, and how its size changed.
- Compares any two versions of a text file, unified or side by side, with the changed words marked.
- Shows any version of a picture, in the formats that your browser knows.
- Shows the text of a deleted file, and downloads any version.
- Lists the conflicts, which are files that were changed on two devices at once, and compares the copy that Syncthing
  kept with the current file. It says whose change won. Whose change is in the copy is not known, as Syncthing does not
  record it.

There is no database, no login and nothing is ever written. To restore a file, use Syncthing's own UI. To resolve a
conflict, take over what you need from the copy and delete it on any device.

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

The times are from an Apple M1 Pro. A Raspberry Pi takes longer, above all to scan a
hard disk or an SD card.

## Run it

Try it on sample data (needs a container tool with Compose, Node and Make), then open <http://localhost:18485>:

```sh
make run
```

On your own data. The commands use `docker`, but nothing here depends on it: with Podman, write `podman` instead.

```sh
docker run -d --name syncthing-history \
  --read-only --cap-drop ALL \
  --user 1000:1000 \
  -e SCAN_DIRS=/data \
  -e TZ=Europe/Berlin \
  -v /srv/syncthing:/data:ro \
  -p 127.0.0.1:8080:8080 \
  ghcr.io/romnovi/syncthing-history
```

[compose.yaml](compose.yaml) runs Syncthing and the viewer together. Both use the volume `syncthing-data`, which the
viewer can only read. To use a directory instead, set `SYNCTHING_DATA` to its path. The viewer is built from source.

```sh
docker compose up -d --build
```

Open Syncthing at <http://localhost:18384>, add your device and a folder, and turn on **File Versioning** for that
folder. Without it Syncthing keeps no old versions. The viewer is at <http://localhost:18485>.

If the machine already runs Syncthing, start only the viewer:

```sh
SYNCTHING_DATA=/srv/syncthing docker compose up -d --build syncthing-history
```

Four things to get right:

- **User.** Use the UID:GID Syncthing runs as, or the version directories cannot be read. Rootless Podman also needs
  `--userns=keep-id`.
- **TZ.** Use Syncthing's time zone. Version names contain local time without a zone.
- **Port.** Anyone who can open the page can read every file in the folders. Keep it on `127.0.0.1`, or
  put it behind a VPN or a reverse proxy with a login.
- **Name.** The page opens by IP address or as `localhost`. To use another name, such as `nas.local` or the one of your
  reverse proxy, add it to `ALLOWED_HOSTS`. This stops other web sites from reading your files through your browser.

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

### Names of devices

A conflict copy has only the start of a device's ID in its name. To see "Laptop" instead of "device ABCDEFG", give the
viewer Syncthing's API key, which is in Syncthing under **Actions → Settings**. With [compose.yaml](compose.yaml), put it
into a file named `.env` next to it and start the viewer again:

```
SYNCTHING_API_KEY=your-key
```

The viewer only ever sends `GET /rest/config/devices`, and only if there are conflicts. Syncthing has no key with fewer
rights, though: whoever has it can change all of Syncthing's settings. Without it, everything else works the same.

## What the history cannot show

- Syncthing saves a version only when a change arrives **from another device**. Edits made on the machine itself are
  not saved there. Run this viewer on a machine where you rarely edit, such as a home server.
- A file is listed as added while it has no saved versions. After its first change only the change is listed.
- The time a file was added is when it arrived on this machine. If the file system does not keep that, it is the time
  the file was written.
- A renamed or moved file looks like one deleted and one added file.
- When a file is changed on two devices at once, Syncthing keeps the change that lost only as a conflict copy, not in
  `.stversions`. It keeps ten copies per file, or none if the folder's `maxConflicts` is 0. Copies are not listed if
  `.stignore` has a pattern for them, such as `*.sync-conflict-*`.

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

[MIT](LICENSE). The container image includes the licenses of the software it is built from, in `/licenses`.
