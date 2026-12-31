import { describe, expect, it } from 'vitest';
import { profileFileName, suggestCopyName } from './profile-names';

describe('suggestCopyName', () => {
  it('numbers the copy', () => {
    expect(suggestCopyName('Default', ['Default'])).toBe('Default (2)');
  });

  it('skips taken names, whatever their case, and does not stack numbers', () => {
    expect(suggestCopyName('Default (2)', ['Default', 'default (2)'])).toBe('Default (3)');
  });
});

it('makes a file name that Windows accepts', () => {
  const day = new Date(2026, 2, 7, 23, 59);
  expect(profileFileName('Co-op: Alaska / Taymyr?', day)).toBe(
    'Co-op Alaska Taymyr 2026-03-07.snowman',
  );
  expect(profileFileName('???', day)).toBe('profile 2026-03-07.snowman');
  expect(profileFileName('Ends with a dot.', day)).toBe('Ends with a dot 2026-03-07.snowman');
});

it('dates a shared file by the player’s own calendar', () => {
  expect(profileFileName('Co-op', new Date(2026, 11, 31, 0, 5))).toBe('Co-op 2026-12-31.snowman');
  expect(profileFileName('Co-op', new Date(2026, 11, 31, 23, 55))).toBe('Co-op 2026-12-31.snowman');
});
