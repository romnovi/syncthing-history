// Creates a sample Syncthing folder with version history. With --all, also the other
// folders that the browser tests need.
//
//   node tests/fixtures/make.mjs <directory> [--all]
//
// Set TZ to the zone the viewer will use; tags are written in local time.

import { mkdirSync, utimesSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';

const [target, option] = process.argv.slice(2);
if (!target) {
  console.error('usage: node make.mjs <directory> [--all]');
  process.exit(1);
}

const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const now = Math.floor(Date.now() / 1000);

function write(path, content, mtime) {
  const file = join(target, path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, content);
  utimesSync(file, mtime, mtime);
}

function tagged(path, unix) {
  const d = new Date(unix * 1000);
  const pad = (n, width = 2) => String(n).padStart(width, '0');
  const tag =
    `${pad(d.getFullYear(), 4)}${pad(d.getMonth() + 1)}${pad(d.getDate())}` +
    `-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`;
  const slash = path.lastIndexOf('/') + 1;
  const dot = path.lastIndexOf('.');
  return dot >= slash ? `${path.slice(0, dot)}~${tag}${path.slice(dot)}` : `${path}~${tag}`;
}

/** Contents oldest first, each with its age in seconds. The last is live unless deleted. */
function history(folder, path, steps, deletedAgo) {
  steps.forEach(([ago, content], i) => {
    const next = steps[i + 1]?.[0] ?? deletedAgo;
    if (next === undefined) write(`${folder}/${path}`, content, now - ago);
    else write(`${folder}/.stversions/${tagged(path, now - next)}`, content, now - ago);
  });
}

write('Notes/.stfolder/marker', '', now);

const list = (...items) => `# Shopping\n\n${items.map((i) => `- ${i}`).join('\n')}\n`;
history('Notes', 'Shopping.md', [
  [9 * DAY, list('milk', 'bread')],
  [6 * DAY, list('milk', 'bread', 'eggs')],
  [2 * DAY, list('oat milk', 'bread', 'eggs', 'coffee')],
  [3 * HOUR, list('oat milk', 'eggs', 'coffee', 'rice')],
  [10 * MINUTE, list('oat milk', 'coffee', 'rice')],
]);
history('Notes', 'Journal/2026/Plans for spring.md', [
  [30 * DAY, 'Plant tomatoes.\n'],
  [10 * DAY, 'Plant tomatoes and beans.\n'],
  [1 * DAY, 'Plant tomatoes and beans.\nRepair the fence.\n'],
]);
history('Notes', 'Recipes/Crème brûlée.md', [
  [20 * DAY, 'Cream, eggs, sugar.\n'],
  [5 * HOUR, 'Cream, eggs, sugar, vanilla.\n'],
]);
history('Notes', 'Books to read.md', [[2 * HOUR, '# Books\n\n- The Left Hand of Darkness\n']]);

/** What another device wrote at the same time, before the change of the device `winner` won. */
function conflict(folder, path, ago, winner, content) {
  const name = tagged(path, now - ago).replace(/~(\d{8}-\d{6})/, `.sync-conflict-$1-${winner}`);
  write(`${folder}/${name}`, content, now - ago);
}
const trip = (...lines) => `# Lisbon\n\n${lines.map((l) => `- ${l}`).join('\n')}\n`;
history('Notes', 'Trip to Lisbon.md', [
  [8 * DAY, trip('Flight on Friday', 'Book a hotel')],
  [2 * DAY, trip('Flight on Friday, 9:40', 'Hotel in Alfama, two nights', 'Tram 28')],
]);
conflict('Notes', 'Trip to Lisbon.md', 2 * DAY + 20 * MINUTE, 'ABCDEFG', trip('Flight on Friday', 'Hotel in Alfama, three nights', 'Bring the camera'));
conflict('Notes', 'Trip to Lisbon.md', 8 * DAY + 20 * MINUTE, 'HIJKLMN', trip('Flight on Friday', 'Ask Ana for tips'));
// Deleted on one device while it was changed on another.
conflict('Notes', 'Recipes/Pancakes.txt', 3 * DAY, 'HIJKLMN', 'Flour, milk, a pinch of salt.\n');

history('Notes', 'Old idea.txt', [[40 * DAY, 'Maybe later.\n']], 4 * HOUR);

// Long enough that the lines between the two changes are folded.
const packing = (tickets, last = '') => `# Packing list

- ${tickets}
- Passport
- Insurance card
- Some cash

## Clothes

- Rain jacket
- Two pairs of shoes
- Socks
- Sweater
- Swimwear
- Sun hat

## Bathroom

- Toothbrush
- Sunscreen
- Plasters

## Electronics

- Phone charger
- Power adapter
- Headphones
- E-reader

## Before leaving

- Water the plants
- Close the windows
- Take out the rubbish
${last}`;
history('Notes', 'Packing list.md', [
  [12 * DAY, packing('Train tickets')],
  [26 * HOUR, packing('Flight tickets', '- Leave the keys with Ana\n')],
]);

/** A PNG image. `color` returns the colour at a point, and is averaged to smooth the edges. */
function png(width, height, color) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const [length, checksum] = [Buffer.alloc(4), Buffer.alloc(4)];
    length.writeUInt32BE(data.length);
    checksum.writeUInt32BE(crc32(body));
    return Buffer.concat([length, body, checksum]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 2], 8); // 8 bits per channel, RGB
  const pixels = Buffer.alloc((width * 3 + 1) * height);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const points = [0.25, 0.75].flatMap((dy) => [0.25, 0.75].map((dx) => color(x + dx, y + dy)));
      for (const i of [0, 1, 2]) {
        const channel = points.reduce((sum, rgb) => sum + ((rgb >> (16 - 8 * i)) & 255), 0) / points.length;
        pixels[y * (width * 3 + 1) + 1 + x * 3 + i] = Math.round(channel);
      }
    }
  }
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([signature, chunk('IHDR', header), chunk('IDAT', deflateSync(pixels)), chunk('IEND', Buffer.alloc(0))]);
}

/** A flower bed in front of a fence, just planted or in bloom. */
const garden = (inBloom) =>
  png(480, 300, (x, y) => {
    const oval = (cx, cy, rx, ry) => ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 < 1;
    for (const [i, petals] of [0xe4572e, 0xf3a712, 0xd64d8b, 0xf7f3e3, 0xe4572e, 0x8e5bb5, 0xf3a712].entries()) {
      const [cx, cy] = [48 + i * 64, inBloom ? 150 + ((i * 37) % 50) : 236];
      if (inBloom) {
        const [distance, angle] = [Math.hypot(x - cx, y - cy), Math.atan2(y - cy, x - cx)];
        if (distance < 8) return 0x7a4a1e;
        if (distance < 21 + 5 * Math.cos(7 * angle)) return petals;
      }
      if (Math.abs(x - cx) < 2 && y > cy && y < 252) return 0x3f8f3f;
      const leaves = inBloom ? [230, 15, 6] : [237, 8, 4];
      if (oval(cx - leaves[1], leaves[0], leaves[1], leaves[2]) || oval(cx + leaves[1], leaves[0], leaves[1], leaves[2])) return 0x57a84f;
    }
    if (y > 246 + 3 * Math.sin(x / 30)) return 0x79553d;
    const across = Math.abs((x % 40) - 20);
    if (across < 12 && y > 128 + across * 0.8) return 0xfdfdfb;
    if ((y > 156 && y < 166) || (y > 212 && y < 222)) return 0xe9e9e4;
    if (oval(390, 58, 28, 28)) return 0xffd75e;
    if (oval(120, 260, 260, 110) || oval(430, 270, 220, 100)) return 0x8cc474;
    return 0xbfe3f5;
  });
history('Notes', 'Journal/2026/Garden.png', [[25 * DAY, garden(false)], [5 * DAY, garden(true)]]);

// The rest is not in the demo, to keep it simple.
if (option !== '--all') process.exit();
for (const folder of ['Photos', 'Documents', 'work/Projects']) write(`${folder}/.stfolder/marker`, '', now);

const circle = (r, color) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><circle cx="100" cy="100" r="${r}" fill="${color}"/></svg>\n`;
history('Photos', 'logo.svg', [
  [12 * DAY, circle(40, 'teal')],
  [8 * DAY, circle(70, 'teal')],
  [1 * DAY, circle(70, 'orange')],
]);

// One the browser cannot show, one that became empty, and one that is no picture at all.
const noise = (seed) => Buffer.from(Array.from({ length: 600 }, (_, i) => (i * i * seed) % 256));
history('Photos', 'Camera/IMG_2041.heic', [[20 * DAY, noise(3)], [9 * DAY, noise(5)]]);
history('Photos', 'Camera/Scan.png', [[20 * DAY, garden(true)], [9 * DAY, '']]);
history('work/Projects', 'site/app.wasm', [[15 * DAY, noise(7)], [9 * DAY, noise(11)]]);

const env = (port, extra = '') => `PORT=${port}\nHOST=localhost\n${extra}`;
history('work/Projects', 'site/.env', [
  [15 * DAY, env(3000)],
  [30 * MINUTE, env(8080, 'DEBUG=1\n')],
]);
history('work/Projects', 'site/Makefile', [
  [15 * DAY, 'build:\n\tvite build\n'],
  [26 * HOUR, 'build:\n\tpnpm build\n\ntest:\n\tpnpm test\n'],
]);
const server = (port, greeting, log = '') => `import { createServer } from 'node:http';

const port = ${port};
const routes = new Map();

${Array.from({ length: 24 }, (_, i) => `routes.set('/item/${i}', () => 'Item ${i}');`).join('\n')}

routes.set('/', () => '${greeting}');

createServer((request, response) => {
${log}  const route = routes.get(request.url);
  response.statusCode = route ? 200 : 404;
  response.end(route ? route() : 'Not found');
}).listen(port);
`;
history('work/Projects', 'site/src/server.js', [
  [15 * DAY, server(3000, 'Hello')],
  [6 * DAY, server(8080, 'Hello')],
  [5 * DAY, server(8080, 'Hello there, visitor', '  console.log(request.method, request.url);\n')],
]);
history('work/Projects', 'site/src/index.html', [[15 * DAY, '<h1>Hello</h1>\n'], [7 * DAY, '<h1>Hello there</h1>\n']], 2 * DAY);

// Too long to be shown whole.
const log = (last) => `${Array.from({ length: 6000 }, (_, i) => `line ${i + 1}`).join('\n')}\n${last}\n`;
history('work/Projects', 'logs/sync.log', [[50 * DAY, log('stopped')], [45 * DAY, log('started')]]);

// Trash can versioning keeps the plain name, and the mtime is the time of deletion.
write('Documents/.stversions/Contracts/Lease~final.txt', 'Signed copy.\n', now - 5 * DAY);
write('Documents/.stversions/Notes.txt', 'Older text.\n', now - 90 * MINUTE);
write('Documents/Notes.txt', 'Current text, somewhat longer.\n', now - 90 * MINUTE);
