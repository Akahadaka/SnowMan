import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { NEVER_SENT, SENT_WITH_EACH_EVENT, USAGE_EVENTS } from './usage-data-list';

// The tests of the app and of the relay share this file.
const examples: { name: string }[] = JSON.parse(
  readFileSync(new URL('../../../functions/tests/events.json', import.meta.url), 'utf8'),
);

describe('the list of what is sent', () => {
  it('has a line for every event, and none for anything else', () => {
    const names = examples.map((event) => event.name);
    expect(names.length).toBeGreaterThan(0);
    expect(USAGE_EVENTS.map((event) => event.name).sort()).toEqual([...new Set(names)].sort());
    for (const { name, text } of USAGE_EVENTS) {
      expect(text.trim(), name).not.toBe('');
    }
  });

  it('names what goes along with each event', () => {
    const text = SENT_WITH_EACH_EVENT.join(' ');
    for (const part of ['random', 'version', 'Windows', 'country', 'time']) {
      expect(text).toContain(part);
    }
  });

  it('does not say that the IP address stays unseen', () => {
    expect(NEVER_SENT).not.toContain('IP');
  });
});
