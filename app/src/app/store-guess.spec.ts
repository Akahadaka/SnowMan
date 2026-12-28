import { describe, expect, it } from 'vitest';
import { createTestState } from './backend.test-data';
import type { DetectedGame } from './backend.types';
import { guessStore, settingsForStore } from './store-guess';

it.each([
  ['D:\\SteamLibrary\\steamapps\\common\\SnowRunner', 'steam'],
  ['C:\\Program Files\\Epic Games\\SnowRunner', 'epic'],
  ['D:\\Games\\SnowRunner', 'other'],
])('guesses the store of %s as %s', (path, store) => {
  expect(guessStore(path)).toBe(store);
});

describe('settingsForStore', () => {
  const steam: DetectedGame = {
    store: 'steam',
    installPath: 'D:\\Steam\\SnowRunner',
    modsPath: 'C:\\Docs\\Mods',
    profileConfigPath: 'C:\\user_profile.cfg',
  };
  const epic: DetectedGame = {
    ...steam,
    store: 'epic',
    installPath: 'E:\\Epic\\SnowRunner',
    profileConfigPath: 'C:\\user_profile.dat',
  };
  const current = { ...createTestState().settings, ...steam };

  it('takes over the paths of the chosen store', () => {
    expect(settingsForStore('epic', [steam, epic], current, false)).toEqual(epic);
  });

  it('keeps a mods folder that the player chose, unless the game does not use it', () => {
    const own = { ...current, modsPath: 'F:\\Mods' };
    expect(settingsForStore('epic', [epic], own, false)?.modsPath).toBe('F:\\Mods');
    expect(settingsForStore('epic', [epic], own, true)?.modsPath).toBe('C:\\Docs\\Mods');
  });

  it('keeps the current copy if the store has several', () => {
    const second = { ...steam, installPath: 'E:\\Steam\\SnowRunner' };
    const now = { ...current, store: 'other' as const, installPath: second.installPath };
    expect(settingsForStore('steam', [steam, second], now, false)?.installPath).toBe(
      second.installPath,
    );
  });

  it('finds nothing for a store without the game', () => {
    expect(settingsForStore('epic', [steam], current, false)).toBeNull();
    expect(settingsForStore('other', [steam], current, false)).toBeNull();
  });
});
