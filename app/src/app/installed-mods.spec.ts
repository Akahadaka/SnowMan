import { describe, expect, it } from 'vitest';
import { createTestEntry, createTestMod, createTestState } from './backend.test-data';
import {
  filterInstalledMods,
  findActiveProfile,
  isLastUse,
  listInstalledMods,
  listModsOutsideProfile,
  listPinnedVersions,
} from './installed-mods';

const state = createTestState([
  createTestMod('a', { name: 'Mud &amp; Tyres', author: 'Ivan', tags: ['Truck'] }),
  createTestMod('b', { name: 'Better Lights', updateAvailable: true }),
  createTestMod('c', { name: 'Winch Range', tags: ['Tweaks'] }),
]);
state.profiles[0].mods[2].enabled = false;

const keys = (mods: { key: string }[]) => mods.map((mod) => mod.key);

describe('listInstalledMods', () => {
  it('joins the profile with the library in load order and skips lost entries', () => {
    const shuffled = createTestState(state.library);
    shuffled.profiles[0].mods = ['c', 'ghost', 'a'].map((key) =>
      createTestEntry(createTestMod(key)),
    );
    expect(listInstalledMods(shuffled).map((mod) => [mod.key, mod.index])).toEqual([
      ['c', 0],
      ['a', 2],
    ]);
  });

  it('shows the version that the profile uses, whatever the order of the library', () => {
    const old = createTestMod('x', { fileId: 1, version: '1.0', updateAvailable: true });
    const current = createTestMod('x', { fileId: 2, version: '2.0' });
    for (const library of [
      [old, current],
      [current, old],
    ]) {
      const state = createTestState(library);
      state.profiles[0].mods = [createTestEntry(old)];
      expect(listInstalledMods(state).map((item) => item.mod.version)).toEqual(['1.0']);
    }
  });

  it('offers no update for a pinned mod', () => {
    const state = createTestState([createTestMod('x', { updateAvailable: true })]);
    expect(listInstalledMods(state)[0].canUpdate).toBe(true);
    state.profiles[0].mods[0].pinned = true;
    const [item] = listInstalledMods(state);
    expect(item.canUpdate).toBe(false);
    expect(filterInstalledMods([item], '', 'attention')).toEqual([]);
  });

  it('copes with a missing active profile', () => {
    const lost = createTestState([], { activeProfileId: 'nope' });
    expect(findActiveProfile(lost)).toBeNull();
    expect(listInstalledMods(lost)).toEqual([]);
  });
});

describe('listModsOutsideProfile', () => {
  it('offers usable mods from other profiles', () => {
    const broken = createTestMod('broken');
    broken.plan.strategy = 'unsupported';
    const other = createTestState([createTestMod('here'), createTestMod('elsewhere'), broken]);
    other.profiles[0].mods = other.profiles[0].mods.slice(0, 1);
    expect(listModsOutsideProfile(other).map((mod) => mod.key)).toEqual(['elsewhere']);
  });

  it('offers a mod once, in the newest version there is here', () => {
    const versions = [3, 7, 5].map((fileId) => createTestMod('x', { fileId }));
    const other = createTestState(versions);
    other.profiles[0].mods = [];
    expect(listModsOutsideProfile(other).map((mod) => mod.fileId)).toEqual([7]);
    versions[1].plan.strategy = 'unsupported';
    expect(listModsOutsideProfile(other), 'the engine would add the newest').toEqual([]);
  });
});

describe('isLastUse', () => {
  it('knows whether another profile uses the same version', () => {
    const old = createTestMod('x', { fileId: 1 });
    const state = createTestState([old, createTestMod('x', { fileId: 2 })]);
    state.profiles[0].mods = [createTestEntry(old)];
    const other = { ...state.profiles[0], id: 'p2', mods: [createTestEntry(state.library[1])] };
    state.profiles.push(other);
    expect(isLastUse(state, 'p1', state.profiles[0].mods[0])).toBe(true);
    other.mods = [createTestEntry(old)];
    expect(isLastUse(state, 'p1', state.profiles[0].mods[0])).toBe(false);
  });

  it('counts only pinned uses when an update takes the others along', () => {
    const old = createTestMod('x', { fileId: 1 });
    const state = createTestState([old]);
    const other = { ...state.profiles[0], id: 'p2', mods: [createTestEntry(old)] };
    state.profiles.push(other);
    expect(isLastUse(state, 'p1', createTestEntry(old), true)).toBe(true);
    other.mods[0].pinned = true;
    expect(isLastUse(state, 'p1', createTestEntry(old), true)).toBe(false);
  });
});

describe('listPinnedVersions', () => {
  it('names the profiles that pinned each version', () => {
    const old = createTestMod('x', { fileId: 1 });
    const state = createTestState([old, createTestMod('x', { fileId: 2 }), createTestMod('y')]);
    state.profiles[0].mods = [createTestEntry(state.library[1])];
    expect(listPinnedVersions(state, 'x')).toEqual([]);
    const pinned = { ...createTestEntry(old), pinned: true };
    state.profiles.push({ ...state.profiles[0], id: 'p2', name: 'Crew', mods: [pinned] });
    expect(listPinnedVersions(state, 'x')).toEqual([{ mod: old, profileNames: ['Crew'] }]);
  });
});

describe('filterInstalledMods', () => {
  const mods = listInstalledMods(state);

  it('matches every word against decoded names, authors and tags', () => {
    expect(keys(filterInstalledMods(mods, 'mud & ivan'))).toEqual(['a']);
    expect(keys(filterInstalledMods(mods, ' TWEAKS '))).toEqual(['c']);
    expect(keys(filterInstalledMods(mods, ''))).toEqual(['a', 'b', 'c']);
    expect(filterInstalledMods(mods, 'mud lights')).toEqual([]);
  });

  it('filters by status', () => {
    expect(keys(filterInstalledMods(mods, '', 'enabled'))).toEqual(['a', 'b']);
    expect(keys(filterInstalledMods(mods, '', 'disabled'))).toEqual(['c']);
    expect(keys(filterInstalledMods(mods, '', 'attention'))).toEqual(['b']);
  });
});
