import { expect, test } from 'vitest';
import type { Hunk } from './client';
import { gaps, sideBySide, unified } from './diff';

const hunk: Hunk = {
  a: 5,
  b: 7,
  rows: [
    [' ', 'same'],
    ['-', 'one ', 'old'],
    ['-', 'two'],
    ['+', 'one ', 'new'],
    [' ', 'end'],
    ['+', 'last'],
  ],
};

test('unified numbers both sides', () => {
  expect(unified(hunk).map((r) => [r.op, r.a, r.b])).toEqual([
    [' ', 5, 7],
    ['-', 6, null],
    ['-', 7, null],
    ['+', null, 8],
    [' ', 8, 9],
    ['+', null, 10],
  ]);
});

test('sideBySide pairs removed with added lines', () => {
  const rows = sideBySide(hunk).map((pair) => pair.map((cell) => cell && `${cell.line}${cell.op}${cell.parts.join('|')}`));
  expect(rows).toEqual([
    ['5 same', '7 same'],
    ['6-one |old', '8+one |new'],
    ['7-two', null],
    ['8 end', '9 end'],
    [null, '10+last'],
  ]);
});

test('gaps count hidden lines', () => {
  expect(gaps([hunk], 30)).toEqual([6, 20]);
  expect(gaps([hunk, { a: 20, b: 21, rows: [['-', 'x']] }], 20)).toEqual([6, 10, 0]);
  expect(gaps([], 12)).toEqual([12]);
});
