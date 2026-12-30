const UNITS = ['KB', 'MB', 'GB', 'TB'];

export function bytes(n: number): string {
  if (Math.abs(n) < 1000) return `${n} B`;
  let unit = -1;
  do {
    n /= 1000;
    unit++;
  } while (Math.abs(n) >= 999.5 && unit < UNITS.length - 1);
  return `${n.toFixed(Math.abs(n) < 9.95 ? 1 : 0)} ${UNITS[unit]}`;
}

export function count(n: number, singular: string, plural = `${singular}s`): string {
  return `${n.toLocaleString('en')} ${n === 1 ? singular : plural}`;
}

const date = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric' });
const dateThisYear = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short' });
const clock = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });
const full = new Intl.DateTimeFormat('en-GB', { dateStyle: 'full', timeStyle: 'long' });

export const time = (unix: number) => clock.format(unix * 1000);
export const fullTime = (unix: number) => full.format(unix * 1000);

export function day(unix: number, now = Date.now()): string {
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  const start = new Date(unix * 1000).setHours(0, 0, 0, 0);
  // Rounded, because a day with a DST change is not 24 hours long.
  const ago = Math.round((midnight - start) / 86_400_000);
  if (ago === 0) return 'today';
  if (ago === 1) return 'yesterday';
  const sameYear = new Date(now).getFullYear() === new Date(unix * 1000).getFullYear();
  return (sameYear ? dateThisYear : date).format(unix * 1000);
}

/** What a list says about a file: its versions, or when it arrived if it has none. */
export function versionsOf(file: { versions: number; changed: number }): string {
  return file.versions ? `${count(file.versions, 'version')}, ${day(file.changed)}` : `added ${day(file.changed)}`;
}

/** Splits a path into its directory (with trailing slash) and file name. */
export function splitPath(path: string): [dir: string, name: string] {
  const slash = path.lastIndexOf('/') + 1;
  return [path.slice(0, slash), path.slice(slash)];
}

/** Groups consecutive items that fall on the same day. */
export function byDay<T>(items: T[], unix: (item: T) => number): { day: string; items: T[] }[] {
  const groups: { day: string; items: T[] }[] = [];
  for (const item of items) {
    const label = day(unix(item));
    const last = groups.at(-1);
    if (last?.day === label) last.items.push(item);
    else groups.push({ day: label, items: [item] });
  }
  return groups;
}
