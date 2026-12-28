import { describe, expect, it } from 'vitest';
import { createTestMod, createTestState } from './backend.test-data';
import {
  filterInstalledMods,
  findActiveProfile,
  listInstalledMods,
  listModsOutsideProfile,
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
    shuffled.profiles[0].mods = ['c', 'ghost', 'a'].map((key) => ({
      key,
      enabled: true,
      selected: null,
    }));
    expect(listInstalledMods(shuffled).map((mod) => [mod.key, mod.index])).toEqual([
      ['c', 0],
      ['a', 2],
    ]);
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
