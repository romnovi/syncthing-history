/**
 * Stands in for the server in the demo on the web: plays back what a real one
 * answered (see demo/record.mjs), and searches by itself. Not part of the app.
 */
import type { FileInfo, History, Overview, SearchResult, TextMatch, TextSearchResult, Tree } from './lib/client';
import { words } from './lib/format';

interface Recording {
  /** Unix time. */
  recorded: number;
  answers: Record<string, unknown>;
  files: { folder: string; path: string; id: string; name: string; data: string }[];
}

const bytes = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
const now = () => Math.floor(Date.now() / 1000);

// The clock of the demo starts on the evening of the latest Wednesday that is not
// among the first ten days of a month. With the sample data, only then are there
// changes from today, yesterday, this week, last week and this month.
const day = new Date();
while (day.getDay() !== 3 || day.getDate() <= 10) day.setDate(day.getDate() - 1);
const behind = Date.now() - day.setHours(18, 0, 0, 0);
const clock = Date.now;
Date.now = () => clock() - behind;

/** The same for all requests that have the same answer. */
function key(url: string): string {
  const [name, query] = url.split('?');
  const params = new URLSearchParams(query);
  // Everything is on the first page here, and texts are shown from their start.
  for (const paging of ['limit', 'before', 'line']) params.delete(paging);
  const used = [...params].filter(([, value]) => value && value !== 'false').sort();
  return `${name}?${new URLSearchParams(used)}`;
}

const load = window.fetch;

/** Prepares a function that answers like the server. */
async function start() {
  const text = await (await load('./demo.json')).text();
  const { recorded } = JSON.parse(text) as Recording;
  const age = now() - recorded;
  // Moves all times, so that the last changes are from just now.
  const { answers, files } = JSON.parse(text, (_, value: unknown) =>
    typeof value === 'number' && value > 1e9 ? value + age : value,
  ) as Recording;

  const known = new Map(Object.entries(answers).map(([url, answer]) => [key(url), answer]));
  const overview = known.get('folders?') as Overview;
  const order = overview.folders.map((f) => f.name);
  const all: FileInfo[] = Object.entries(answers)
    .filter(([url]) => url.startsWith('tree?') && url.endsWith('deleted=true'))
    .flatMap(([, answer]) => (answer as Tree).files)
    .sort((a, b) => order.indexOf(a.folder) - order.indexOf(b.folder) || (a.path < b.path ? -1 : 1));

  const content = new Map(files.map((f) => [`${f.folder}\n${f.path}\n${f.id}`, f]));

  function searchNames(wanted: string[], list: FileInfo[]): SearchResult {
    const has = (text: string) => wanted.every((word) => text.toLowerCase().includes(word));
    const inName = (f: FileInfo) => has(f.path.split('/').at(-1)!);
    const found = list.filter((f) => has(f.path));
    return { files: [...found.filter(inName), ...found.filter((f) => !inName(f))], truncated: false };
  }

  function searchText(wanted: string[], list: FileInfo[]): TextSearchResult {
    const matches = list.flatMap(({ folder, path, state }): TextMatch[] => {
      const { live, versions } = known.get(key(`history?${new URLSearchParams({ folder, path })}`)) as History;
      for (const id of [...(live ? ['live'] : []), ...versions.map((v) => v.id)]) {
        const text = new TextDecoder().decode(bytes(content.get(`${folder}\n${path}\n${id}`)!.data));
        if (text.includes('\0')) continue;
        const lines = text.split('\n');
        const line = lines.findIndex((l) => wanted.every((word) => l.toLowerCase().includes(word)));
        if (line >= 0) return [{ folder, path, state, id, line: line + 1, text: lines[line]!.trim() }];
      }
      return [];
    });
    return { files: matches, searched: list.length, total: list.length, next: null };
  }

  function answer(url: string): unknown {
    const [name, query] = url.split('?');
    const params = new URLSearchParams(query);
    if (name === 'rescan') {
      overview.scanned = now();
      overview.scan++;
      return {};
    }
    if (!name!.startsWith('search')) return known.get(key(url));
    const folder = params.get('folder');
    const list = all.filter((f) => !folder || f.folder === folder);
    return (name === 'search' ? searchNames : searchText)(words(params.get('q') ?? ''), list);
  }

  const file = (params: URLSearchParams) =>
    content.get(['folder', 'path', 'v'].map((name) => params.get(name)).join('\n'));
  return { answer, file };
}

const server = start();

window.fetch = async (input, options) => {
  const url = String(input);
  if (!url.startsWith('api/')) return load(input, options);
  const found = (await server).answer(url.slice('api/'.length));
  return found ? Response.json(found) : Response.json({ error: 'This is not in the demo.' }, { status: 404 });
};

addEventListener('click', async (event) => {
  const url = (event.target as Element).closest('a[download]')?.getAttribute('href');
  if (!url?.startsWith('api/raw?')) return;
  event.preventDefault();
  const file = (await server).file(new URLSearchParams(url.split('?')[1]));
  if (!file) return;
  const href = URL.createObjectURL(new Blob([bytes(file.data)]));
  Object.assign(document.createElement('a'), { href, download: file.name }).click();
  setTimeout(() => URL.revokeObjectURL(href), 60_000);
});

const note = document.createElement('a');
note.href = 'https://github.com/romnovi/syncthing-history#readme';
note.textContent = 'Demo data · README';
note.style.cssText = `
  position: fixed; right: 16px; bottom: 8px; z-index: 2; padding: 5px 12px; border-radius: 6px;
  background: var(--accent); color: var(--bg); font-size: 13px; text-decoration: none;`;
document.body.append(note);
