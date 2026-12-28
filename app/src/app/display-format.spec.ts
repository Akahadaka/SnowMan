import { describe, expect, it } from 'vitest';
import type { TaskProgress } from './backend.types';
import {
  describeVersion,
  describeTask,
  formatBytes,
  formatCount,
  formatTimeSince,
  formatUnixDate,
  pluralise,
  progressPercent,
} from './display-format';

const task = (patch: Partial<TaskProgress>): TaskProgress => ({
  key: 'modio-1',
  label: 'Mod',
  phase: 'downloading',
  received: 0,
  total: 0,
  error: '',
  ...patch,
});

describe('formatBytes', () => {
  it.each([
    [0, '0 B'],
    [-5, '0 B'],
    [Number.NaN, '0 B'],
    [512, '512 B'],
    [1536, '1.5 KB'],
    [150 * 1024 * 1024, '150 MB'],
    [2.5 * 1024 ** 3, '2.5 GB'],
  ])('formats %d as %s', (bytes, expected) => {
    expect(formatBytes(bytes)).toBe(expected);
  });
});

describe('counts and dates', () => {
  it('shortens counts', () => {
    expect(formatCount(950)).toBe('950');
    expect(formatCount(12_345)).toBe('12.3K');
  });

  it('formats Unix seconds and hides unknown dates', () => {
    expect(formatUnixDate(1_700_000_000)).toBe('14 Nov 2023');
    expect(formatUnixDate(0)).toBe('');
  });

  it.each([
    [0, 'never'],
    [1_000_000 - 5, 'just now'],
    [1_000_000 + 50, 'just now'],
    [1_000_000 - 60, '1 minute ago'],
    [1_000_000 - 7200, '2 hours ago'],
    [1_000_000 - 86_400 * 3, '3 days ago'],
  ])('describes the time since %d as %s', (seconds, expected) => {
    expect(formatTimeSince(seconds, 1_000_000)).toBe(expected);
  });

  it('pluralises', () => {
    expect(pluralise(1, 'mod')).toBe('1 mod');
    expect(pluralise(0, 'mod')).toBe('0 mods');
    expect(pluralise(2, 'entry', 'entries')).toBe('2 entries');
  });
});

describe('task progress', () => {
  it('computes a clamped percentage', () => {
    expect(progressPercent({ received: 1, total: 3 })).toBe(33);
    expect(progressPercent({ received: 9, total: 3 })).toBe(100);
    expect(progressPercent({ received: 9, total: 0 })).toBeNull();
  });

  it('describes each phase', () => {
    expect(describeTask(task({ received: 50, total: 100 }))).toBe('Downloading 50%');
    expect(describeTask(task({ received: 2048 }))).toBe('Downloading 2.0 KB');
    expect(describeTask(task({ phase: 'analysing' }))).toBe('Analysing…');
    expect(describeTask(task({ phase: 'failed', error: 'No disk space' }))).toBe('No disk space');
  });
});

describe('describeVersion', () => {
  it('decodes the version and copes without one', () => {
    expect(describeVersion('1.2 &amp; hotfix')).toBe('version 1.2 & hotfix');
    expect(describeVersion('')).toBe('the version without a number');
  });
});
