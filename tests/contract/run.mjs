// Lets two real Syncthing nodes create versions, then checks that the viewer
// reads them the same way Syncthing itself does.
//
//   node tests/contract/run.mjs
//
// Needs a container tool (CONTAINER_TOOL, docker by default) and the
// syncthing-history:latest image. Everything it creates is named
// sth-contract-* and removed at the end.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';

const SYNCTHING = process.env.SYNCTHING_IMAGE ?? 'syncthing/syncthing:latest';
const VIEWER = process.env.IMAGE ?? 'syncthing-history:latest';
const TZ = 'Europe/Berlin'; // not UTC, so a time zone mistake cannot go unnoticed
const KEY = 'contract-test';
const run = `sth-contract-${process.pid}`;
const TYPES = {
  simple: { type: 'simple', params: { keep: '10' } },
  staggered: { type: 'staggered', params: { maxAge: '0' } },
  trashcan: { type: 'trashcan', params: { cleanoutDays: '0' } },
};
// Every file is replaced twice within a few seconds. Staggered versioning keeps
// one version per 30 seconds at first, and trash can versioning only ever one.
const KEPT = { simple: 2, staggered: 1, trashcan: 1 };

const TOOL = process.env.CONTAINER_TOOL ?? 'docker';
const tool = (...args) => execFileSync(TOOL, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const quietly = (...args) => {
  try {
    tool(...args);
  } catch {}
};
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

async function until(what, check, seconds = 60) {
  const end = Date.now() + seconds * 1000;
  for (;;) {
    const value = await check().catch(() => undefined);
    if (value) return value;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(200);
  }
}

const url = (container, port) => `http://${tool('port', container, port).split('\n')[0]}`;

async function startNode(name) {
  const container = `${run}-${name}`;
  tool(
    ...['run', '--detach', '--name', container, '--network', run, '--env', `TZ=${TZ}`, '--env', `STGUIAPIKEY=${KEY}`],
    ...['--env', 'STGUIADDRESS=0.0.0.0:8384', '--volume', `${container}:/var/syncthing`],
    ...['--publish', '127.0.0.1::8384', SYNCTHING],
  );
  const base = url(container, '8384');
  const api = async (path, method = 'GET', body) => {
    const response = await fetch(`${base}/rest/${path}`, {
      method,
      headers: { 'X-API-Key': KEY },
      body: body && JSON.stringify(body),
    });
    const text = await response.text();
    if (!response.ok) throw new Error(`${path}: ${response.status} ${text}`);
    return text.startsWith('{') || text.startsWith('[') ? JSON.parse(text) : text;
  };
  const id = await until(`${name} to start`, async () => (await api('system/status')).myID);
  // Files are written inside the container, as the user Syncthing runs as.
  const sh = (script) => tool('exec', '--user', '1000:1000', container, 'sh', '-ec', script);
  return { name, container, api, id, sh };
}

async function main() {
  const started = Math.floor(Date.now() / 1000);
  tool('network', 'create', run);
  const [source, target] = await Promise.all([startNode('source'), startNode('target')]);

  await Promise.all(
    [[source, target], [target, source]].map(async ([node, peer]) => {
      await node.api('config/options', 'PATCH', {
        globalAnnounceEnabled: false, localAnnounceEnabled: false, relaysEnabled: false, natEnabled: false, urAccepted: -1,
      });
      await node.api('config/devices', 'POST', { deviceID: peer.id, name: `The ${peer.name}`, addresses: [`tcp://${peer.container}:22000`] });
      for (const [id, versioning] of Object.entries(TYPES)) {
        node.sh(`mkdir -p /var/syncthing/data/${id}`);
        await node.api('config/folders', 'POST', {
          id, path: `/var/syncthing/data/${id}`, devices: [{ deviceID: node.id }, { deviceID: peer.id }],
          fsWatcherEnabled: false, rescanIntervalS: 0, versioning: node === target ? versioning : undefined,
        });
      }
    }),
  );

  // Applies a change on the source and waits until the target has it.
  const sync = async (script, done) => {
    for (const id of Object.keys(TYPES)) source.sh(`cd /var/syncthing/data/${id}; ${script}`);
    await Promise.all(Object.keys(TYPES).map((id) => source.api(`db/scan?folder=${id}`, 'POST')));
    await until(`sync of: ${script}`, async () => {
      for (const id of Object.keys(TYPES)) target.sh(`cd /var/syncthing/data/${id}; ${done}`);
      return true;
    });
  };
  // Written long before it arrives, and never changed.
  const added = 'dir with space/new.md';
  const names = ['notes.md', 'archive.tar.gz', '.bashrc', 'Makefile', 'dir with space/a~b.txt', 'Crème brûlée.md'];
  const each = (body) => names.map((n) => `f='${n}'; ${body}`).join('; ');
  await sync(`mkdir -p 'dir with space'; ${each('echo one > "$f"')}; echo new > '${added}'; touch -d '2020-01-01 00:00' '${added}'`, `${each('grep -q one "$f"')}; grep -q new '${added}'`);
  await sync(each('echo second > "$f"'), each('grep -q second "$f"'));
  await sleep(1100); // tags have a resolution of one second
  await sync(`${each('echo number three > "$f"')}; rm Makefile`, `grep -q three 'Crème brûlée.md'; grep -q three .bashrc; test ! -e Makefile`);
  await until('all changes', async () => {
    const all = await Promise.all(Object.keys(TYPES).map((id) => target.api(`db/completion?folder=${id}`)));
    return all.every((c) => c.needItems === 0 && c.needDeletes === 0);
  });

  const viewer = `${run}-viewer`;
  tool(
    ...['run', '--detach', '--name', viewer, '--read-only', '--cap-drop=ALL', '--user=1000:1000', '--env', `TZ=${TZ}`],
    ...['--network', run, '--env', `SYNCTHING_URL=http://${target.container}:8384`, '--env', `SYNCTHING_API_KEY=${KEY}`],
    ...['--env', 'SCAN_DIRS=/st/data', '--volume', `${target.container}:/st:ro`, '--publish', '127.0.0.1::8080', VIEWER],
  );
  const base = url(viewer, '8080');
  const get = (path) => fetch(`${base}/api/${path}`).then((r) => (r.ok ? r.json() : Promise.reject(new Error(`${path}: ${r.status}`))));
  const info = await until('the viewer', async () => {
    const body = await get('status');
    return body.scanned && body;
  });
  assert.deepEqual(info.problems, []);
  assert.deepEqual(info.folders.map((f) => f.name), Object.keys(TYPES).sort());

  for (const id of Object.keys(TYPES)) {
    // What Syncthing's own "Versions" dialog would show.
    const expected = await target.api(`folder/versions?folder=${id}`);
    let versions = 0;
    for (const name of names) {
      const query = new URLSearchParams({ folder: id, path: name });
      const ours = await get(`versions?${query}`);
      assert.equal(ours.state, name === 'Makefile' ? 'deleted' : 'live', `${id}: ${name}`);
      const seconds = (text) => Math.floor(Date.parse(text) / 1000);
      // Syncthing leaves trash can files with a tilde out of its list; we show them.
      if (id === 'trashcan' && name.includes('~')) {
        assert.equal(ours.versions.length, 1);
      } else {
        assert.deepEqual(
          ours.versions.map((v) => [v.replaced, v.written ?? v.replaced, v.size]),
          expected[name].map((v) => [seconds(v.versionTime), seconds(v.modTime), v.size]).sort((a, b) => b[0] - a[0]),
          `${id}: ${name}`,
        );
      }
      versions += ours.versions.length;

      // The content behind each entry, which also proves that the file is found.
      const contents = await Promise.all(
        ours.versions.map(({ id }) => fetch(`${base}/api/content?${query}&version=${id}`).then((r) => r.text())),
      );
      const history = ['second\n', 'one\n'];
      if (id === 'simple') assert.deepEqual(contents, history, `${id}: ${name}`);
      else assert.ok(contents.length === 1 && history.includes(contents[0]), `${id}: ${name}: ${contents}`);
      if (name !== 'Makefile') {
        const diff = await get(`diff?${query}&from=${ours.versions[0].id}&to=live`);
        assert.deepEqual(diff.hunks[0].rows, [['-', contents[0].trim()], ['+', 'number three']], `${id}: ${name}`);
      }
    }
    assert.equal(versions, names.length * KEPT[id], `${id}: number of versions`);

    // Syncthing's own files must not be among them.
    assert.equal(info.folders.find((f) => f.name === id).files, names.length + 1, `${id}: number of files`);
    const news = (await get(`changes?folder=${id}&limit=200`)).items.filter((i) => i.kind === 'added');
    assert.deepEqual(news.map((i) => i.path), [added], id);
    const arrival = await get(`versions?${new URLSearchParams({ folder: id, path: added })}`);
    assert.equal(new Date(arrival.live.written * 1000).getUTCFullYear(), 2019, `${id}: written in Berlin's 2020`);
    assert.ok(arrival.added >= started && arrival.added <= info.scanned, `${id}: arrived at ${arrival.added}`);
    console.log(`ok ${id}: ${names.length} files, ${versions} versions`);
  }

  // Both nodes change the same files while they are apart. The older change, of the
  // target, loses. One file is deleted on the source instead.
  const folder = 'simple';
  const both = names.filter((n) => n !== 'Makefile').concat('LICENSE');
  const change = (node, content, date) =>
    node.sh(`cd /var/syncthing/data/${folder}; ${both.map((n) => `echo ${content} > '${n}'; touch -d '${date}' '${n}'`).join('; ')}`);
  await source.api('system/pause', 'POST');
  change(source, 'theirs', '2026-01-02 10:00:00');
  source.sh(`rm '/var/syncthing/data/${folder}/${added}'`);
  change(target, 'ours', '2026-01-01 10:00:00');
  target.sh(`cd /var/syncthing/data/${folder}; echo ours > '${added}'; touch -d '2026-01-01 10:00:00' '${added}'`);
  await Promise.all([source, target].map((node) => node.api(`db/scan?folder=${folder}`, 'POST')));
  const apart = Math.floor(Date.now() / 1000);
  await source.api('system/resume', 'POST');
  const conflicts = both.concat(added);
  const listed = await until('the conflicts', async () => {
    await fetch(`${base}/api/scans`, { method: 'POST' });
    // The names of the devices come last.
    await until('the end of the scan', async () => !(await get('status')).scanning);
    const found = (await get(`conflicts?folder=${folder}`)).conflicts;
    return found.length === conflicts.length && found;
  });
  assert.deepEqual(listed.map((c) => c.path).sort(), [...conflicts].sort());
  for (const { path, version, state, winner, changed } of listed) {
    // The copies are files from before, under a new name.
    assert.ok(changed >= apart && changed <= Date.now() / 1000, `${path}: conflict at ${changed}, not after ${apart}`);
    // The device in the name of the copy is not the one that wrote it. Syncthing knows what it is called.
    assert.deepEqual(winner, { id: source.id.slice(0, 7), name: 'The source' }, path);
    const query = new URLSearchParams({ folder, path });
    assert.equal(state, path === added ? 'deleted' : 'live', path);
    const file = await get(`versions?${query}`);
    assert.deepEqual(file.conflicts.map((c) => [c.id, c.written, c.size]), [[version, Date.UTC(2026, 0, 1, 9) / 1000, 5]], path);
    assert.deepEqual((await get(`text?${query}&version=${version}`)).text, ['ours'], path);
    if (state === 'deleted') continue;
    const diff = await get(`diff?${query}&from=live&to=${version}`);
    assert.deepEqual(diff.hunks[0].rows, [['-', 'theirs'], ['+', 'ours']], path);
  }
  assert.deepEqual((await get('status')).problems, []);
  console.log(`ok conflicts: ${listed.length} files`);
}

try {
  await main();
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  for (const name of ['source', 'target', 'viewer']) quietly('rm', '--force', `${run}-${name}`);
  for (const name of ['source', 'target']) quietly('volume', 'rm', `${run}-${name}`);
  quietly('network', 'rm', run);
}
