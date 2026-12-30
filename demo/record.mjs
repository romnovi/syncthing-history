// Records what a real server answers about the sample data, for the demo on the
// web. ui/src/demo.ts plays it back.
//
//   node demo/record.mjs <file>
//
// Needs a container tool (CONTAINER_TOOL, docker by default) and the
// syncthing-history:latest image.

import { writeFileSync } from 'node:fs';
import { start } from '../tests/e2e/container.ts';

// A real server asks Syncthing for these, but there is none for the sample data.
const DEVICES = { ABCDEFG: 'Laptop', HIJKLMN: 'Phone' };
const named = (key, value) => (key === 'winner' && value ? { ...value, name: DEVICES[value.id] ?? null } : value);

const stop = await start();
try {
  const load = async (url) => {
    const response = await fetch(`${process.env.BASE_URL}/api/${url}`);
    if (!response.ok) throw new Error(`${url}: ${response.status}`);
    return response;
  };
  const answers = {};
  const get = async (name, params = {}) => {
    const url = `${name}?${new URLSearchParams(params)}`;
    return (answers[url] = JSON.parse(await (await load(url)).text(), named));
  };

  const files = [];
  /** Follows every link the page can show. */
  async function directory(folder, path) {
    await get('directory', { folder, path });
    const { dirs, files } = await get('directory', { folder, path, deleted: true });
    for (const { name } of dirs) await directory(folder, path ? `${path}/${name}` : name);
    for (const file of files) await versions({ folder, path: file.path });
  }
  async function versions(file) {
    if (answers[`versions?${new URLSearchParams(file)}`]) return;
    const { live, versions, conflicts } = await get('versions', file);
    const ids = [...(live ? ['live'] : []), ...versions.map((v) => v.id), ...conflicts.map((c) => c.id)];
    for (const to of ids) {
      const response = await load(`content?${new URLSearchParams({ ...file, version: to })}`);
      const name = decodeURIComponent(response.headers.get('content-disposition').split("''")[1]);
      files.push({ ...file, id: to, name, data: Buffer.from(await response.arrayBuffer()).toString('base64') });
      await get('text', { ...file, version: to });
      for (const from of ids.filter((id) => id !== to)) {
        const diff = await get('diff', { ...file, from, to });
        if (diff.unchanged_fits) await get('diff', { ...file, from, to, unchanged: true });
      }
    }
  }

  const { folders, scanned } = await get('status');
  await get('changes', { limit: 1000 });
  await get('conflicts');
  for (const { name } of folders) {
    await get('changes', { folder: name, limit: 1000 });
    await directory(name, '');
    // Files that only have conflict copies are in no directory.
    const { conflicts } = await get('conflicts', { folder: name });
    for (const { folder, path } of conflicts) await versions({ folder, path });
  }
  writeFileSync(process.argv[2], JSON.stringify({ recorded: scanned, answers, files }));
  console.log(`${Object.keys(answers).length} answers and ${files.length} files recorded`);
} finally {
  stop();
}
