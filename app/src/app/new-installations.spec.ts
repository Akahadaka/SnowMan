import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { stubLocalStorage } from './backend.test-bridge';
import { createTestState, epicGame, otherGame, steamGame } from './backend.test-data';
import { announceNewInstallations } from './new-installations';

const both = createTestState([], { installations: [steamGame, epicGame] });
const NOTICE = 'SnowRunner was also found on Epic. Switch above the profile.';

describe('announceNewInstallations', () => {
  beforeEach(() => void stubLocalStorage());
  afterEach(() => void vi.unstubAllGlobals());

  it('announces a second installation once, also after a restart', () => {
    expect(announceNewInstallations(createTestState())).toBe('');
    expect(announceNewInstallations(both)).toBe(NOTICE);
    expect(announceNewInstallations(both)).toBe('');
  });

  it('says nothing on the first start, where the player is asked to choose', () => {
    expect(announceNewInstallations({ ...both, activeInstallationId: '' })).toBe('');
    expect(announceNewInstallations(both)).toBe('');
  });

  it('announces it to a player who comes from a version that knew only one game', () => {
    expect(announceNewInstallations(both)).toBe(NOTICE);
  });

  it('does not announce a folder that the player added', () => {
    announceNewInstallations(createTestState());
    const added = { ...epicGame, isDetected: false };
    const state = { ...both, installations: [steamGame, added] };
    expect(announceNewInstallations({ ...state, activeInstallationId: added.id })).toBe('');
    expect(announceNewInstallations(state)).toBe('');
  });

  it('names the folder of a copy that belongs to no store', () => {
    const installations = [steamGame, otherGame];
    expect(announceNewInstallations({ ...both, installations })).toBe(
      'SnowRunner was also found in D:\\Copy. Switch above the profile.',
    );
  });

  it('names the folder in words if two games have the same store', () => {
    const installations = ['C:\\Games', 'D:\\B$&'].map((installPath) => ({
      ...steamGame,
      id: installPath === 'C:\\Games' ? steamGame.id : 'steam-2',
      installPath,
      name: `Steam (${installPath})`,
      phrase: `the Steam game in ${installPath}`,
    }));
    expect(announceNewInstallations({ ...both, installations })).toBe(
      'SnowRunner was also found on Steam in D:\\B$&. Switch above the profile.',
    );
  });

  it('survives damaged storage, and stays silent if nothing can be remembered', () => {
    localStorage.setItem('snowman.seen-installations', '{broken');
    expect(announceNewInstallations(both)).toBe(NOTICE);

    vi.stubGlobal('localStorage', {
      getItem: () => null,
      setItem: () => {
        throw new Error('Full');
      },
    });
    expect(announceNewInstallations(both)).toBe('');
  });
});
