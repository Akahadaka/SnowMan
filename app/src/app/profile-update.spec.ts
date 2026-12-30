import { describe, expect, it } from 'vitest';
import type { KnownProfile, ModChange, OwnChange } from './backend.types';
import {
  chooseWay,
  describeChange,
  describeKnown,
  describeOwnChange,
  explainOwnChange,
  keepsWay,
  listWays,
} from './profile-update';

const change = (patch: Partial<ModChange> = {}): ModChange => ({
  name: 'Winch',
  kind: 'added',
  from: '',
  to: '',
  ...patch,
});

const own = (patch: Partial<OwnChange> = {}): OwnChange => ({
  key: '',
  name: 'Winch',
  kind: 'switchedOff',
  isKept: true,
  ...patch,
});

const known = (patch: Partial<KnownProfile> = {}): KnownProfile => ({
  id: 'p1',
  name: 'Crew',
  isCertain: true,
  isOlder: false,
  knownAt: '2026-12-20T10:00:00Z',
  isChangedSince: false,
  hasBase: true,
  canMerge: false,
  changes: [change()],
  ownChanges: [],
  ...patch,
});

const ways = (profile: KnownProfile | null) => listWays(profile).map(({ way }) => way);

describe('the ways to import a shared profile', () => {
  it('only makes a new one if the profile is not here yet', () => {
    expect(ways(null)).toEqual(['new']);
    expect(chooseWay(null)).toBe('new');
  });

  it('updates a profile that the player left alone', () => {
    expect(ways(known())).toEqual(['match', 'new']);
    expect(listWays(known())[0].label).toBe('Update “Crew”');
    expect(chooseWay(known())).toBe('match');
  });

  it('offers to merge what the player has changed', () => {
    const changed = known({ canMerge: true, ownChanges: [own()] });
    expect(ways(changed)).toEqual(['match', 'merge', 'new']);
    expect(listWays(changed)[0].label).toBe('Make “Crew” match the shared profile');
    expect(chooseWay(changed)).toBe('match');
    // Everything that was changed is overruled, so there is nothing to merge.
    const overruled = known({ ownChanges: [own({ isKept: false })] });
    expect(ways(overruled)).toEqual(['match', 'new']);
    expect(listWays(overruled)[0].label).toBe('Make “Crew” match the shared profile');
  });

  it('does not promise to keep more than it can tell', () => {
    const hint = (hasBase: boolean) => listWays(known({ canMerge: true, hasBase }))[1].hint;
    expect(hint(true)).toContain('keeps your own changes');
    expect(hint(false)).toContain('Keeps the mods that only you have.');
  });

  it('keeps what the player chose as long as it is still offered', () => {
    const merge = known({ canMerge: true });
    expect(keepsWay('merge', merge, merge)).toBe(true);
    expect(keepsWay('merge', merge, known({ canMerge: false }))).toBe(false);
    expect(keepsWay('match', merge, known({ id: 'other' }))).toBe(false);
    expect(keepsWay('new', null, null)).toBe(true);
    expect(keepsWay(null, merge, merge)).toBe(false);
  });

  it('chooses nothing that could be a mistake', () => {
    expect(chooseWay(known({ isOlder: true }))).toBe('new');
    expect(chooseWay(known({ isCertain: false }))).toBe('new');
    expect(chooseWay(known({ hasBase: false })), 'the player’s own profile').toBeNull();
  });

  it('has nothing to update if both are the same', () => {
    const same = known({ changes: [] });
    expect(ways(same)).toEqual(['new']);
    expect(chooseWay(same)).toBeNull();
    expect(describeKnown(same, '')).toEqual({
      text: '“Crew” already is like this shared profile.',
      isWarning: false,
    });
  });
});

describe('describeKnown', () => {
  it('says which profile it is', () => {
    expect(describeKnown(known(), '2026-12-28T12:00:00Z')).toEqual({
      text: 'This is a newer “Crew”, shared on 28 December 2026.',
      isWarning: false,
    });
    expect(describeKnown(known({ knownAt: '' }), '').text).toBe(
      'You already have this profile: “Crew”.',
    );
    expect(describeKnown(known({ isCertain: false }), '').text).toBe(
      'You have a profile with the same name, “Crew”. SnowMan cannot tell whether it is the same one.',
    );
  });

  it('warns about an old file', () => {
    expect(describeKnown(known({ isOlder: true }), '2026-12-28T12:00:00Z')).toEqual({
      text: '“Crew” already has what was new in this version, which was shared on 28 December 2026. It has changed since.',
      isWarning: true,
    });
    expect(describeKnown(known({ isOlder: true }), '2026-12-10T12:00:00Z')).toEqual({
      text: 'This is an old version of “Crew”. It was shared on 10 December 2026, and yours was shared on 20 December 2026.',
      isWarning: true,
    });
    expect(
      describeKnown(known({ isOlder: true, isChangedSince: true }), '2026-12-10T12:00:00Z').text,
    ).toBe(
      'This is an old version of “Crew”. It was shared on 10 December 2026, and you have changed yours since, on 20 December 2026.',
    );
  });

  it('gives the time if the days are the same', () => {
    const sameDay = known({ isOlder: true, knownAt: '2026-12-20T10:00:00Z' });
    expect(describeKnown(sameDay, '2026-12-20T09:00:00Z').text).toMatch(
      /shared on 20 December 2026 at \d\d:00, and yours was shared on 20 December 2026 at \d\d:00\.$/,
    );
  });
});

describe('describing changes', () => {
  it('says what happens to a mod', () => {
    const say = (patch: Partial<ModChange>) => describeChange(change(patch));
    expect(say({ to: '1.2' })).toBe('Winch 1.2: added');
    expect(say({ kind: 'removed', from: '1.0' })).toBe('Winch 1.0: taken out');
    expect(say({ kind: 'version', from: '1.0', to: '1.2' })).toBe('Winch: version 1.0 becomes 1.2');
    expect(say({ kind: 'version', from: '1.0', to: '1.0' })).toBe('Winch: another version');
    expect(say({ kind: 'version', from: '', to: '1.0' })).toBe('Winch: another version, 1.0');
    expect(say({ kind: 'switchedOn' })).toBe('Winch: switched on');
    expect(say({ kind: 'options' })).toBe('Winch: other options');
    expect(say({ kind: 'file' })).toBe('Winch: another file, which you have to fetch yourself');
    expect(say({ kind: 'order', name: '' })).toBe('Another load order');
    expect(say({ name: 'Mud &amp; Snow' })).toBe('Mud & Snow: added');
  });

  it('says what the player did, and what becomes of it', () => {
    expect(describeOwnChange(own())).toBe('Winch: you switched it off');
    expect(describeOwnChange(own({ kind: 'removed' }))).toBe('Winch: you took it out');
    expect(describeOwnChange(own({ kind: 'order', name: '' }))).toBe('You changed the load order');

    const kept = own({ kind: 'added', key: 'winch' });
    const lost = own({ isKept: false });
    expect(explainOwnChange(kept, 'match')).toBe('Will be lost');
    expect(explainOwnChange(kept, 'merge')).toBe('Stays');
    expect(explainOwnChange(lost, 'merge')).toBe('Replaced, the other player changed it too');
    expect(explainOwnChange(kept, 'new')).toBe('');
    expect(explainOwnChange(own({ kind: 'order', isKept: false }), 'merge')).toBe(
      'Replaced by the shared order',
    );
  });
});
