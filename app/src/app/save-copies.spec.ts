import { describe, expect, it, vi } from 'vitest';
import { createTestCopy, localTime } from './backend.test-saves';
import type { SaveCopy } from './backend.types';
import {
  describeCopy,
  describeModChange,
  describeProgress,
  describeReason,
  formatAge,
  formatMoment,
  groupByDay,
  labelSlot,
  sharesMinute,
  startOfDay,
  suggestName,
} from './save-copies';

// Far from UTC, so that a day in the wrong time zone shows, also on a computer in Britain.
vi.hoisted(() => vi.stubEnv('TZ', 'America/New_York'));

const now = localTime(28, 17, 0);
const added = (...names: string[]) => ({ added: names, removed: [], updated: [] });

describe('times of saves', () => {
  it('names the day only if it is another one', () => {
    expect(formatMoment(localTime(28, 16, 44), now)).toBe('16:44');
    expect(formatMoment(localTime(27, 21, 8), now)).toBe('21:08 yesterday');
    expect(formatMoment(localTime(20, 9, 5), now)).toMatch(/^09:05 on .*20 December$/);
  });

  it('says how old a save is, and gives the same day for an old one as its heading', () => {
    expect(formatAge(localTime(26, 17, 0), now)).toBe('2 days ago');
    const evening = new Date(2026, 5, 2, 23, 30).getTime() / 1000;
    expect(formatAge(evening, now)).toBe('on 2 Jun 2026');
    const [day] = groupByDay([createTestCopy('a', { madeAt: evening })], startOfDay(now));
    expect(day.label).toContain('2 June');
  });

  it('shows the seconds of saves from the same minute', () => {
    const copy = createTestCopy('a');
    const later = createTestCopy('b', { madeAt: copy.madeAt + 30 });
    expect(sharesMinute(copy, [later, copy])).toBe(true);
    expect(sharesMinute(copy, [copy, { ...later, slot: 1 }])).toBe(false);
    expect(sharesMinute(copy, [copy, { ...later, madeAt: copy.madeAt + 60 }])).toBe(false);
    expect(formatMoment(later.madeAt, now, true)).toBe('16:44:30');
    const [day] = groupByDay([later, copy], startOfDay(now));
    expect(day.entries.every((entry) => entry.needsSeconds)).toBe(true);
  });
});

describe('what a row says', () => {
  it('names the slot and a special difficulty', () => {
    const slot = { slot: 2, isInUse: true, difficulty: 'normal' } as const;
    expect(labelSlot(slot)).toBe('Slot 2');
    expect(labelSlot({ ...slot, difficulty: 'hard' })).toBe('Slot 2 · Hard');
    expect(labelSlot({ ...slot, difficulty: 'newGamePlus' })).toBe('Slot 2 · New Game+');
    expect(labelSlot({ ...slot, isInUse: false })).toBe('Slot 2 · No readable save now');
  });

  it('describes the save, or says that there is none', () => {
    expect(describeCopy(createTestCopy('a'))).toBe('Black River, rank 1, $2,750');
    expect(describeCopy(createTestCopy('a', { isReadable: false }))).toBe('No readable save');
  });

  it.each([
    [null, null, ''],
    [0, 0, 'Nothing earned or driven since the save before'],
    [2750, 0, '+$2,750'],
    [-1500, 3240, '−$1,500, 3.2 km driven'],
    [0, 12_400, '12 km driven'],
    [0, 30, 'under 0.1 km driven'],
    [500, null, '+$500'],
  ])('describes a change of %j dollars and %j metres', (moneyChange, distanceChange, expected) => {
    expect(describeProgress(createTestCopy('a', { moneyChange, distanceChange }))).toBe(expected);
  });

  it('says why a special copy was made', () => {
    expect(describeReason('saved')).toBe('');
    expect(describeReason('found')).toBe('');
    expect(describeReason('beforeGoingBack')).toBe('Before going back');
    expect(describeReason('mixed')).toContain('Possibly mixed');
  });

  it('lists how the mods changed', () => {
    const change = { added: ['Better Truck'], removed: ['Old Crane'], updated: ['Mud &amp; Snow'] };
    expect(describeModChange(change)).toBe(
      'Better Truck added, Old Crane removed, Mud & Snow updated',
    );
  });

  it('suggests a name', () => {
    expect(suggestName(createTestCopy('a'), 2)).toMatch(/^Black River, 28 Dec.*16:44$/);
    expect(suggestName(undefined, 2)).toBe('Slot 2');
    const long = createTestCopy('a', { map: 'M'.repeat(80) });
    expect(suggestName(long, 2).length).toBeLessThanOrEqual(60);
  });
});

describe('the list by day', () => {
  const list = (copies: SaveCopy[]) =>
    groupByDay(copies, startOfDay(now)).map((day) => ({
      label: day.label,
      entries: day.entries.map(({ copy, modChanges }) => [copy.id, ...modChanges]),
    }));

  it('starts with today', () => {
    const days = list([
      createTestCopy('a'),
      createTestCopy('b', { madeAt: localTime(27, 21, 8) }),
      createTestCopy('c', { madeAt: localTime(27, 0, 0) }),
      createTestCopy('d', { madeAt: localTime(20, 9, 5) }),
    ]);
    expect(days.map((day) => day.entries.flat())).toEqual([['a'], ['b', 'c'], ['d']]);
    expect(days.map((day) => day.label).slice(0, 2)).toEqual(['Today', 'Yesterday']);
    expect(days[2].label).toContain('20 December');
  });

  it('has every day only once, also if an older save was found later', () => {
    const days = list([
      createTestCopy('found', { madeAt: localTime(27, 22, 0), reason: 'found' }),
      createTestCopy('today'),
      createTestCopy('yesterday', { madeAt: localTime(27, 21, 8) }),
    ]);
    expect(days.map((day) => day.entries.flat())).toEqual([['today'], ['found', 'yesterday']]);
  });

  it('shows a change of mods right above the last save from before it', () => {
    const days = list([
      createTestCopy('b', { modChange: added('Better Truck') }),
      createTestCopy('a', { madeAt: localTime(27, 21, 8) }),
    ]);
    expect(days.map((day) => day.entries)).toEqual([[['b', 'Better Truck added']], [['a']]]);
  });

  it('passes over undone saves, and says the same thing only once', () => {
    const [day] = list([
      createTestCopy('c', { modChange: added('Better Truck') }),
      createTestCopy('undone', { isUndone: true, modChange: added('Better Truck') }),
      createTestCopy('a'),
    ]);
    expect(day.entries).toEqual([['c'], ['undone', 'Better Truck added'], ['a']]);
  });

  it('keeps the change with its save if there is no older one', () => {
    const [day] = list([createTestCopy('a', { modChange: added('Better Truck') })]);
    expect(day.entries).toEqual([['a', 'Better Truck added']]);
  });
});
