import { getFolders, rescan as startScan, type Overview } from './client';
import { formatRoute, parseRoute, type Route } from './route';

export const route: Route = $state(parseRoute(location.hash));

addEventListener('hashchange', () => {
  Object.assign(route, parseRoute(location.hash));
  void checkStatus();
});

/** Link to the current view with some parts changed. */
export function href(change: Partial<Route>): string {
  return formatRoute({ ...route, ...change });
}

/** Like following a link, but without adding a step to the browser history. */
export function replaceRoute(change: Partial<Route>) {
  Object.assign(route, change);
  history.replaceState(null, '', formatRoute(route));
}

export const status = $state({
  info: null as Overview | null,
  error: '',
  /** Goes up whenever the server has a new index; lists reload when it changes. */
  generation: 0,
});

/** How differences are laid out. Remembered in the browser. */
export const layout = $state({ split: localStorage.getItem('layout') === 'split' });

export function setLayout(split: boolean) {
  layout.split = split;
  localStorage.setItem('layout', split ? 'split' : 'unified');
}

let timer: ReturnType<typeof setTimeout> | undefined;

/**
 * Asks the server about its index, and keeps asking only while it is scanning.
 * An open but idle page therefore sends nothing and lets disks sleep.
 */
export async function checkStatus() {
  clearTimeout(timer);
  try {
    const info = await getFolders();
    if (status.info && status.info.scan !== info.scan) status.generation++;
    status.info = info;
    status.error = '';
  } catch (error) {
    status.error = (error as Error).message;
  }
  clearTimeout(timer);
  if (status.info?.scanning && !status.error) timer = setTimeout(checkStatus, 700);
}

document.addEventListener('visibilitychange', () => {
  if (!document.hidden) void checkStatus();
});

export async function rescan() {
  // If this fails, so does the status check, which shows why.
  await startScan().catch(() => undefined);
  await checkStatus();
}

/**
 * Loads something from the server, and again when a value that `load` reads
 * changes. Must be called while a component is created.
 */
export function resource<T>(load: (options: { signal: AbortSignal }) => Promise<T>) {
  let data = $state.raw<T | null>(null);
  let error = $state('');

  $effect(() => {
    void status.generation;
    const controller = new AbortController();
    load({ signal: controller.signal }).then(
      (result) => {
        data = result;
        error = '';
      },
      (reason: Error) => {
        if (controller.signal.aborted) return;
        data = null;
        error = reason.message;
      },
    );
    return () => controller.abort();
  });

  return {
    get data() {
      return data;
    },
    get error() {
      return error;
    },
  };
}
