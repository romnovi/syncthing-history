import { afterEach, expect, test, vi } from 'vitest';
import { getDownloadContentUrl, listVersions, startScan } from './client';
import { byPeriod, bytes, count, day, groupCopies, isPicture, mark, period, splitPath, winnerOf } from './format';
import { formatRoute, parseRoute } from './route';

test('bytes', () => {
  const cases: [number, string][] = [
    [0, '0 B'],
    [999, '999 B'],
    [1000, '1.0 KB'],
    [9_940, '9.9 KB'],
    [9_960, '10 KB'],
    [999_499, '999 KB'],
    [999_500, '1.0 MB'],
    [5e15, '5000 TB'],
    [-2500, '-2.5 KB'],
  ];
  for (const [n, text] of cases) expect(bytes(n)).toBe(text);
});

test('pictures are known by their name', () => {
  for (const path of ['a.png', 'Trip/IMG 1.JPG', 'b.jpeg', 'c.webp', 'd.HEIC']) expect(isPicture(path)).toBe(true);
  for (const path of ['logo.svg', 'png', 'a.png.txt', 'photos.jpg/list', 'scan.pdf']) expect(isPicture(path)).toBe(false);
});

test('count', () => {
  expect(count(1, 'file')).toBe('1 file');
  expect(count(1200, 'file')).toBe('1,200 files');
});

test('day uses calendar days, not 24-hour periods', () => {
  const at = (...args: [number, number, number, number, number]) => new Date(...args).getTime();
  const now = at(2026, 2, 30, 0, 5);
  expect(day(at(2026, 2, 30, 0, 1) / 1000, now)).toBe('today');
  expect(day(at(2026, 2, 29, 23, 59) / 1000, now)).toBe('yesterday');
  expect(day(at(2026, 2, 28, 23, 59) / 1000, now)).toBe('28 Mar');
  expect(day(at(2025, 11, 31, 12, 0) / 1000, now)).toBe('31 Dec 2025');
});

test('periods get longer with time', () => {
  const at = (year: number, month: number, date: number, hour = 12) => new Date(year, month - 1, date, hour).getTime();
  const wednesday = at(2026, 12, 30, 1);
  const label = (...args: Parameters<typeof at>) => period(at(...args) / 1000, wednesday);
  expect(label(2026, 12, 31, 0)).toBe('in the future');
  expect(label(2026, 12, 30, 23)).toBe('today');
  expect(label(2026, 12, 29, 0)).toBe('yesterday');
  expect(label(2026, 12, 28, 0)).toBe('this week');
  expect(label(2026, 12, 27, 23)).toBe('last week');
  expect(label(2026, 12, 21, 0)).toBe('last week');
  expect(label(2026, 12, 20, 23)).toBe('this month');
  expect(label(2026, 11, 30)).toBe('November');
  expect(label(2025, 12, 31)).toBe('December 2025');
  // On a Monday this week has no earlier days, and a week may cross two years.
  expect(period(at(2026, 12, 26) / 1000, at(2026, 12, 28))).toBe('last week');
  expect(period(at(2026, 12, 31) / 1000, at(2027, 1, 6))).toBe('last week');
  expect(period(at(2026, 12, 27) / 1000, at(2027, 1, 6))).toBe('December 2026');
});

test('byPeriod never repeats a period', () => {
  const now = new Date(2026, 11, 30, 12).getTime();
  const days = Array.from({ length: 800 }, (_, i) => now / 1000 + (3 - i) * 86_400);
  const labels = byPeriod(days, (n) => n, now).map((g) => g.period);
  expect(labels.slice(0, 7)).toEqual(['in the future', 'today', 'yesterday', 'this week', 'last week', 'this month', 'November']);
  expect(new Set(labels).size).toBe(labels.length);
});

test('mark', () => {
  expect(mark('Oat MILK, more milk', 'milk oat')).toEqual(['', 'Oat', ' ', 'MILK', ', more ', 'milk', '']);
  expect(mark('Crème', 'CRÈME')).toEqual(['', 'Crème', '']);
  expect(mark('a.b (c) [d] /e\\', '. (c) [ / \\')).toEqual(['a', '.', 'b ', '(c)', ' ', '[', 'd] ', '/', 'e', '\\', '']);
  expect(mark('nothing', 'x')).toEqual(['nothing']);
  expect(mark('no search', ' ')).toEqual(['no search']);
});

test('groupCopies', () => {
  const file = (path: string, of?: string) => ({ path, conflict_of: of ? { path: of } : null });
  const files = [file('a.md'), file('a.1.md', 'a.md'), file('a.2.md', 'a.md'), file('b.md'), file('gone.1.md', 'gone.md')];
  expect(groupCopies(files)).toEqual([
    { file: files[0], copies: 2 },
    { file: files[3], copies: 0 },
    { file: files[4], copies: 0 },
  ]);
});

test('winnerOf', () => {
  expect(winnerOf({ id: 'ABCDEFG', name: 'Laptop' })).toBe('The change from Laptop won');
  expect(winnerOf({ id: 'ABCDEFG', name: null })).toBe('The change from device ABCDEFG won');
  expect(winnerOf(null)).toBe('The change from one device won');
});

test('splitPath', () => {
  expect(splitPath('a/b/c.md')).toEqual(['a/b/', 'c.md']);
  expect(splitPath('c.md')).toEqual(['', 'c.md']);
});

test('routes survive a round trip', () => {
  const file = { folder: 'x', path: '50% #1?.md', v: '20260101-000000', from: 'none', line: '7' };
  const route = { tab: 'files', scope: 'My & notes', dir: 'a b/ü', q: 'x', inside: '1', ...file } as const;
  expect(parseRoute(formatRoute(route))).toEqual(route);
  expect(formatRoute(parseRoute(''))).toBe('#');
  expect(parseRoute('#tab=nonsense').tab).toBe('history');
  expect(parseRoute('#tab=conflicts').tab).toBe('conflicts');
  // As saved when the files were the start page.
  expect(parseRoute('#scope=Notes&dir=Recipes').tab).toBe('files');
});

afterEach(() => vi.unstubAllGlobals());

test('the client asks relative to the page', async () => {
  const fetch = vi.fn(async () => new Response('{"versions":[]}'));
  vi.stubGlobal('fetch', fetch);
  const file = { folder: 'My & notes', path: 'a b/ü.md' };
  expect(await listVersions(file)).toEqual({ versions: [] });
  expect(fetch).toHaveBeenCalledWith('api/versions?folder=My+%26+notes&path=a+b%2F%C3%BC.md', { method: 'GET' });
  expect(getDownloadContentUrl({ ...file, version: 'live' })).toBe('api/content?folder=My+%26+notes&path=a+b%2F%C3%BC.md&version=live');
});

test('the client explains failures', async () => {
  const answer = (respond: () => Response) => vi.stubGlobal('fetch', async () => respond());
  const file = { folder: 'n', path: 'a' };
  answer(() => Response.json({ error: 'no such folder' }, { status: 404 }));
  await expect(listVersions(file)).rejects.toThrow('no such folder');
  answer(() => new Response('This host name is not allowed.', { status: 403 }));
  await expect(listVersions(file)).rejects.toThrow('The server answered 403.');
  answer(() => {
    throw new TypeError('Failed to fetch');
  });
  await expect(listVersions(file)).rejects.toThrow('The server cannot be reached.');
  answer(() => new Response(null, { status: 202 }));
  expect(await startScan()).toBeUndefined();
});
