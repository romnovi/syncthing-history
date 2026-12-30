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

/** A one-colour PNG image. */
function png(size, red, green, blue) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const [length, checksum] = [Buffer.alloc(4), Buffer.alloc(4)];
    length.writeUInt32BE(data.length);
    checksum.writeUInt32BE(crc32(body));
    return Buffer.concat([length, body, checksum]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header.set([8, 2], 8); // 8 bits per channel, RGB
  const line = [0, ...Array.from({ length: size }, () => [red, green, blue]).flat()];
  const pixels = Buffer.from(Array.from({ length: size }, () => line).flat());
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([signature, chunk('IHDR', header), chunk('IDAT', deflateSync(pixels)), chunk('IEND', Buffer.alloc(0))]);
}
history('Notes', 'Journal/2026/Garden.png', [[25 * DAY, png(64, 121, 85, 61)], [5 * DAY, png(64, 76, 145, 65)]]);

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
