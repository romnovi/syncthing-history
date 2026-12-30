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
- Shows the text of a deleted file, and downloads any version.

There is no database, no login and nothing is ever written. To restore a file, use Syncthing's own UI.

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

Forms of a `SCAN_DIRS` entry:

```
/data                              find Syncthing folders in here
Notes=/data/notes                  the same, with a display name
Notes=/data/notes|/versions/notes  versions kept in a separate directory
```

## What the history cannot show

- Syncthing saves a version only when a change arrives **from another device**. Edits made on the machine itself are
  not saved there. Run this viewer on a machine where you rarely edit, such as a home server.
- A file is listed as added while it has no saved versions. After its first change only the change is listed.
- The time a file was added is when it arrived on this machine. If the file system does not keep that, it is the time
  the file was written.
- A renamed or moved file looks like one deleted and one added file.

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
