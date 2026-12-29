import { afterEach, expect, test, vi } from 'vitest';
import { getDownloadVersionUrl, getHistory, rescan } from './client';
import { byDay, bytes, count, day, splitPath } from './format';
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

test('byDay keeps order and groups neighbours', () => {
  const now = Date.now() / 1000;
  const groups = byDay([now, now - 1e7, now - 1e7], (n) => n);
  expect(groups.map((g) => g.items.length)).toEqual([1, 2]);
});

test('splitPath', () => {
  expect(splitPath('a/b/c.md')).toEqual(['a/b/', 'c.md']);
  expect(splitPath('c.md')).toEqual(['', 'c.md']);
});

test('routes survive a round trip', () => {
  const file = { folder: 'x', path: '50% #1?.md', v: '20260101-000000', from: 'none' };
  const route = { tab: 'files', scope: 'My & notes', dir: 'a b/ü', q: '', ...file } as const;
  expect(parseRoute(formatRoute(route))).toEqual(route);
  expect(formatRoute(parseRoute(''))).toBe('#');
  expect(parseRoute('#tab=nonsense').tab).toBe('recent');
});

afterEach(() => vi.unstubAllGlobals());

test('the client asks relative to the page', async () => {
  const fetch = vi.fn(async () => new Response('{"versions":[]}'));
  vi.stubGlobal('fetch', fetch);
  const file = { folder: 'My & notes', path: 'a b/ü.md' };
  expect(await getHistory(file)).toEqual({ versions: [] });
  expect(fetch).toHaveBeenCalledWith('api/history?folder=My+%26+notes&path=a+b%2F%C3%BC.md', { method: 'GET' });
  expect(getDownloadVersionUrl({ ...file, v: 'live' })).toBe('api/raw?folder=My+%26+notes&path=a+b%2F%C3%BC.md&v=live');
});

test('the client explains failures', async () => {
  const answer = (respond: () => Response) => vi.stubGlobal('fetch', async () => respond());
  const file = { folder: 'n', path: 'a' };
  answer(() => Response.json({ error: 'no such folder' }, { status: 404 }));
  await expect(getHistory(file)).rejects.toThrow('no such folder');
  answer(() => new Response('This host name is not allowed.', { status: 403 }));
  await expect(getHistory(file)).rejects.toThrow('The server answered 403.');
  answer(() => {
    throw new TypeError('Failed to fetch');
  });
  await expect(getHistory(file)).rejects.toThrow('The server cannot be reached.');
  answer(() => new Response(null, { status: 202 }));
  expect(await rescan()).toBeUndefined();
});
