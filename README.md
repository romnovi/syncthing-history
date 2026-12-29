# syncthing-history

A small, read-only web viewer for the file versions Syncthing keeps in `.stversions`.
It shows what changed and when, like a source control history.

![A file's versions on the left and the change between two of them on the right](.github/screenshot.png)

> **Status:** early, but usable. Images and PDFs cannot be compared yet, only downloaded. There is no
> published image yet, so you build it yourself.

Not affiliated with the Syncthing project.

## What it does

- Finds the Syncthing folders under the directories you mount. A folder inside another Syncthing folder is not
  found by itself; list it in `SCAN_DIRS`.
- Lists recent changes and deleted files, newest first.
- Lets you browse and search files that have saved versions.
- Shows a file's versions: when each was written, when it was replaced, and how its size changed.
- Compares any two versions of a text file, unified or side by side, with the changed words marked.
- Shows the text of a deleted file, and downloads any version.

There is no database, no login and nothing is ever written. To restore a file, use Syncthing's own UI.

## Run it

Try it on sample data (needs a container tool with Compose, Node and Make), then open <http://localhost:8080>:

```sh
make run
```

On your own data. The commands use `docker`, but nothing here depends on it: with Podman, write `podman` instead.

```sh
docker build -f Containerfile -t syncthing-history .

docker run -d --name syncthing-history \
  --read-only --cap-drop ALL \
  --user 1000:1000 \
  -e SCAN_DIRS=/data \
  -e TZ=Europe/Berlin \
  -v /srv/syncthing:/data:ro \
  -p 127.0.0.1:8080:8080 \
  syncthing-history
```

[compose.yaml](compose.yaml) does the same for Compose, and adds a health check.

Four things to get right:

- **User.** Use the UID:GID Syncthing runs as, or the version directories cannot be read. Rootless Podman also needs
  `--userns=keep-id`.
- **TZ.** Use Syncthing's time zone. Version names contain local time without a zone.
- **Port.** Anyone who can open the page can read every file that has saved versions. Keep it on `127.0.0.1`, or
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
| `MAX_DIFF_BYTES` | `2097152` | Largest file that is compared as text; bigger ones can be downloaded |
| `ALLOWED_HOSTS` | none | Host names the page may be opened with, comma separated. `*` allows any |

Forms of a `SCAN_DIRS` entry:

```
/data                              find Syncthing folders in here
Notes=/data/notes                  the same, with a display name
Notes=/data/notes|/versions/notes  versions kept in a separate directory
```

## Why some edits are missing

Syncthing saves a version only when a change arrives **from another device**. Edits made on the machine
itself are not saved there. Run this viewer on a machine where you rarely edit, such as a home server.

## Development

```
backend/   Rust server: finds folders, indexes versions, serves the API and the UI
ui/        Svelte app, embedded in the server binary
tests/     sample data, browser tests, a check against real Syncthing
```

Run `make sample`, then `make dev-backend` and `make dev-ui` in two terminals. `make help` lists the rest.

To change the API, edit [openapi.yaml](openapi.yaml), run `make client`, and change the server to match. The type
check then finds what to adapt in the UI, and the server's tests fail if its answers differ from the specification.

## License

[MIT](LICENSE). The container image includes the licenses of the software it is built from, in `/licenses`.
