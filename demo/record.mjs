// Records what a real server answers about the sample data, for the demo on the
// web. ui/src/demo.ts plays it back.
//
//   node demo/record.mjs <file>
//
// Needs a container tool (CONTAINER_TOOL, docker by default) and the
// syncthing-history:latest image.

import { writeFileSync } from 'node:fs';
import start from '../tests/e2e/container.ts';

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
    return (answers[url] = await (await load(url)).json());
  };

  const files = [];
  /** Follows every link the page can show. */
  async function directory(folder, path) {
    await get('tree', { folder, path });
    const tree = await get('tree', { folder, path, deleted: true });
    for (const { name } of tree.dirs) await directory(folder, path ? `${path}/${name}` : name);
    for (const file of tree.files) await versions({ folder, path: file.path });
  }
  async function versions(file) {
    const { live, versions } = await get('history', file);
    const ids = [...(live ? ['live'] : []), ...versions.map((v) => v.id)];
    for (const b of ids) {
      const response = await load(`raw?${new URLSearchParams({ ...file, v: b })}`);
      const name = decodeURIComponent(response.headers.get('content-disposition').split("''")[1]);
      files.push({ ...file, id: b, name, data: Buffer.from(await response.arrayBuffer()).toString('base64') });
      for (const a of ['', ...ids.filter((id) => id !== b)]) {
        const diff = await get('diff', { ...file, a, b });
        if (a && diff.whole_fits) await get('diff', { ...file, a, b, whole: true });
      }
    }
  }

  const { folders, scanned } = await get('folders');
  await get('recent', { limit: 1000 });
  for (const { name } of folders) {
    await get('recent', { folder: name, limit: 1000 });
    await directory(name, '');
  }
  writeFileSync(process.argv[2], JSON.stringify({ recorded: scanned, answers, files }));
  console.log(`${Object.keys(answers).length} answers and ${files.length} files recorded`);
} finally {
  stop();
}
