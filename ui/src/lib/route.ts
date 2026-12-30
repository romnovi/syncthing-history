export type Tab = 'files' | 'history';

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
}

const EMPTY: Route = { tab: 'files', scope: '', dir: '', q: '', inside: '', folder: '', path: '', v: '', from: '' };

export function parseRoute(hash: string): Route {
  const params = new URLSearchParams(hash.replace(/^#/, ''));
  const route = { ...EMPTY };
  for (const key of ['scope', 'dir', 'q', 'inside', 'folder', 'path', 'v', 'from'] as const) route[key] = params.get(key) ?? '';
  if (params.get('tab') === 'history') route.tab = 'history';
  return route;
}

export function formatRoute(route: Route): string {
  const entries = Object.entries(route).filter(([key, value]) => value !== EMPTY[key as keyof Route]);
  return `#${new URLSearchParams(entries)}`;
}
