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

/** Whether a browser may be able to show the file. SVG is not among them, as it is compared as text. */
export const isPicture = (path: string) => /\.(png|jpe?g|jfif|gif|webp|avif|bmp|ico|heic|heif)$/i.test(path);

/** Says whose change won a conflict. `null` if that is not known. */
export function winnerOf(winner: { id: string; name: string | null } | null): string {
  if (!winner) return 'The change from one device won';
  return `The change from ${winner.name ?? `device ${winner.id}`} won`;
}

/**
 * Leaves out the conflict copies of files that are in the list too, and says how many
 * there are of each. A copy whose file is not in the list stays, or nobody would see it.
 */
export function groupCopies<T extends { path: string; conflict_of: { path: string } | null }>(files: T[]) {
  const byPath = new Map(files.map((file) => [file.path, { file, copies: 0 }]));
  for (const { conflict_of } of files) {
    const original = conflict_of && byPath.get(conflict_of.path);
    if (original) original.copies++;
  }
  return [...byPath.values()].filter(({ file }) => !file.conflict_of || !byPath.has(file.conflict_of.path));
}

/** The words of a search, in lower case. */
export const words = (q: string) => q.toLowerCase().split(/\s+/).filter(Boolean);

/** Splits a text so that every second part is a word that was searched for. */
export function mark(text: string, q: string): string[] {
  const escaped = words(q).map((word) => word.replace(/[.*+?^${}()|[\]\\/]/g, '\\$&'));
  if (!escaped.length) return [text];
  return text.split(new RegExp(`(${escaped.join('|')})`, 'iu'));
}

/** Splits a path into its directory (with trailing slash) and file name. */
export function splitPath(path: string): [dir: string, name: string] {
  const slash = path.lastIndexOf('/') + 1;
  return [path.slice(0, slash), path.slice(slash)];
}

const month = new Intl.DateTimeFormat('en-GB', { month: 'long' });
const monthAndYear = new Intl.DateTimeFormat('en-GB', { month: 'long', year: 'numeric' });

/** The span of time something belongs to. The longer ago, the longer the span. */
export function period(unix: number, now = Date.now()): string {
  const date = new Date(unix * 1000);
  const today = new Date(now);
  /** Midnight, some days before or after today. */
  const midnight = (days: number) => new Date(today.getFullYear(), today.getMonth(), today.getDate() + days);
  const monday = -((today.getDay() + 6) % 7);
  if (date >= midnight(1)) return 'in the future';
  if (date >= midnight(0)) return 'today';
  if (date >= midnight(-1)) return 'yesterday';
  if (date >= midnight(monday)) return 'this week';
  if (date >= midnight(monday - 7)) return 'last week';
  if (date.getFullYear() !== today.getFullYear()) return monthAndYear.format(date);
  return date.getMonth() === today.getMonth() ? 'this month' : month.format(date);
}

/** Groups items by period. They must be sorted by time. */
export function byPeriod<T>(items: T[], unix: (item: T) => number, now = Date.now()): { period: string; items: T[] }[] {
  const groups: { period: string; items: T[] }[] = [];
  for (const item of items) {
    const label = period(unix(item), now);
    const last = groups.at(-1);
    if (last?.period === label) last.items.push(item);
    else groups.push({ period: label, items: [item] });
  }
  return groups;
}
