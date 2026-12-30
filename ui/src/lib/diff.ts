import type { Diff, Hunk, Row, VersionText } from './client';

/** One side of a line. `parts` alternate between unchanged and changed text. */
export interface Cell {
  op: ' ' | '-' | '+';
  line: number;
  parts: string[];
}

/** One text, to be shown like a comparison that has no changes. */
export function unchanged(text: VersionText): Diff {
  if (text.kind === 'too_large') return text;
  if (text.kind === 'binary') return { ...text, identical: true };
  const { kind, info, limit, lines, first } = text;
  const rows = text.text.map((line): Row => [' ', line]);
  const complete = rows.length === lines;
  return {
    ...{ kind, identical: !limit, from: info, to: info, limit, added: 0, removed: 0, lines },
    ...{ hunks: lines ? [{ from: first, to: first, rows }] : [], truncated: !complete, unchanged_fits: complete },
  };
}

export interface Unified {
  op: ' ' | '-' | '+';
  a: number | null;
  b: number | null;
  parts: string[];
}

export function unified(hunk: Hunk): Unified[] {
  let { from: a, to: b } = hunk;
  return hunk.rows.map(([op, ...parts]) => ({
    op,
    a: op === '+' ? null : a++,
    b: op === '-' ? null : b++,
    parts,
  }));
}

/** Pairs lines for two columns: within one change, first with first and so on. */
export function sideBySide(hunk: Hunk): [Cell | null, Cell | null][] {
  let { from: a, to: b } = hunk;
  const pairs: [Cell | null, Cell | null][] = [];
  let removed: Cell[] = [];
  let added: Cell[] = [];
  const flush = () => {
    for (let i = 0; i < Math.max(removed.length, added.length); i++) pairs.push([removed[i] ?? null, added[i] ?? null]);
    removed = [];
    added = [];
  };
  for (const [op, ...parts] of hunk.rows) {
    if (op === '-') {
      removed.push({ op, line: a++, parts });
    } else if (op === '+') {
      added.push({ op, line: b++, parts });
    } else {
      flush();
      pairs.push([
        { op, line: a++, parts },
        { op, line: b++, parts },
      ]);
    }
  }
  flush();
  return pairs;
}

/** Number of unchanged lines hidden before each hunk, and after the last one. */
export function gaps(hunks: Hunk[], lines: number): number[] {
  const length = (rows: Row[]) => rows.filter(([op]) => op !== '-').length;
  let position = 1;
  const result = hunks.map((hunk) => {
    const hidden = hunk.to - position;
    position = hunk.to + length(hunk.rows);
    return hidden;
  });
  return [...result, lines + 1 - position];
}
