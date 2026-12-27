import { describe, expect, it } from 'vitest';
import { suggestCopyName } from './profile-names';

describe('suggestCopyName', () => {
  it('numbers the copy', () => {
    expect(suggestCopyName('Default', ['Default'])).toBe('Default (2)');
  });

  it('skips taken names, whatever their case, and does not stack numbers', () => {
    expect(suggestCopyName('Default (2)', ['Default', 'default (2)'])).toBe('Default (3)');
  });
});
