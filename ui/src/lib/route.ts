export type Tab = 'history' | 'files' | 'conflicts';

/** Everything the URL remembers. Kept in the hash, so the server needs no routes. */
export interface Route {
  tab: Tab;
  /** Limits the lists to one folder; empty means all. */
  scope: string;
  dir: string;
  q: string;
  /** Set to search inside files instead of their names. */
  inside: string;
  /** The file whose history is open. */
  folder: string;
  path: string;
  /** The version shown, and the one it is compared with. Empty picks the latest and the one before. */
  v: string;
  from: string;
  /** The line to show, after a search inside files. */
  line: string;
}

const EMPTY: Route = { tab: 'history', scope: '', dir: '', q: '', inside: '', folder: '', path: '', v: '', from: '', line: '' };

export function parseRoute(hash: string): Route {
  const params = new URLSearchParams(hash.replace(/^#/, ''));
  const route = { ...EMPTY };
  for (const key of ['scope', 'dir', 'q', 'inside', 'folder', 'path', 'v', 'from', 'line'] as const) route[key] = params.get(key) ?? '';
  // Links to a directory had no tab while the files were the start page.
  if (params.get('tab') === 'files' || (route.dir && !params.has('tab'))) route.tab = 'files';
  if (params.get('tab') === 'conflicts') route.tab = 'conflicts';
  return route;
}

export function formatRoute(route: Route): string {
  const entries = Object.entries(route).filter(([key, value]) => value !== EMPTY[key as keyof Route]);
  return `#${new URLSearchParams(entries)}`;
}
