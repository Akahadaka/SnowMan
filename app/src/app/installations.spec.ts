import { describe, expect, it } from 'vitest';
import { createTestState, epicGame, otherGame, steamGame } from './backend.test-data';
import type { SessionPhase } from './backend.types';
import {
  describeInstallation,
  describeSwitchLock,
  findSetupStep,
  nameActiveGame,
  nameSessionGame,
} from './installations';

const session = (phase: SessionPhase, game: string) => ({
  phase,
  modded: true,
  message: '',
  game,
  phrase: game ? `the ${game} game` : '',
});

describe('naming the game', () => {
  it('uses the active installation, and the session’s own while one is open', () => {
    const state = createTestState([], {
      installations: [steamGame, epicGame],
      activeInstallationId: epicGame.id,
      session: session('restoring', 'Steam'),
    });
    expect(nameActiveGame(state)).toBe('the Epic game');
    expect(nameSessionGame(state)).toBe('the Steam game');
  });

  it('falls back to the active installation, and then to no name', () => {
    const state = createTestState([], { session: session('idle', '') });
    expect(nameSessionGame(state)).toBe('the Steam game');
    expect(nameSessionGame({ ...state, activeInstallationId: '' })).toBe('the game');
  });

  it('leaves the wording to the backend', () => {
    const state = createTestState([], {
      installations: [steamGame, otherGame],
      activeInstallationId: otherGame.id,
      session: { ...session('running', 'Other'), phrase: otherGame.phrase },
    });
    expect(nameActiveGame(state)).toBe('the game in D:\\Copy');
    expect(nameSessionGame(state)).toBe('the game in D:\\Copy');
    expect(describeInstallation(otherGame)).toBe('Other (D:\\Copy)');
  });

  it('marks an installation that is not there', () => {
    expect(describeInstallation(steamGame)).toBe('Steam');
    expect(describeInstallation({ ...epicGame, isFound: false })).toBe('Epic (not found)');
  });
});

describe('describeSwitchLock', () => {
  it('allows switching only between sessions', () => {
    expect(describeSwitchLock(createTestState())).toBe('');
    for (const phase of ['deploying', 'starting', 'running', 'restoring', 'waiting'] as const) {
      const state = createTestState([], { session: session(phase, 'Steam') });
      expect(describeSwitchLock(state)).toContain('session');
    }
  });

  it('names the game that has to be restored first', () => {
    const state = createTestState([], { needsRestore: true, session: session('idle', 'Epic') });
    expect(describeSwitchLock(state)).toContain('Restore the files of the Epic game first');
    const lock = describeSwitchLock({ ...state, onlyModsFolderLeft: true });
    expect(lock).toBe('Restore the Mods folder first. Then you can switch.');
  });
});

describe('findSetupStep', () => {
  it('asks to choose while no installation is active, with none or several listed', () => {
    for (const installations of [[], [steamGame, epicGame]]) {
      const state = createTestState([], { installations, activeInstallationId: '' });
      expect(findSetupStep(state)).toBe('choose');
    }
  });

  it('tells a chosen folder that does not work from one that does', () => {
    expect(findSetupStep(createTestState([], { gameReady: false }))).toBe('repair');
    expect(findSetupStep(createTestState())).toBe('none');
    expect(findSetupStep(null)).toBe('none');
  });

  it('never hides an open session or a restore that is due', () => {
    const state = createTestState([], { activeInstallationId: '' });
    expect(findSetupStep({ ...state, needsRestore: true })).toBe('none');
    expect(findSetupStep({ ...state, session: session('waiting', 'Steam') })).toBe('none');
  });
});
