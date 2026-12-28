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
  expect(profileFileName('Co-op: Alaska / Taymyr?')).toBe('Co-op Alaska Taymyr.snowman');
  expect(profileFileName('???')).toBe('profile.snowman');
  expect(profileFileName('Ends with a dot.')).toBe('Ends with a dot.snowman');
});
