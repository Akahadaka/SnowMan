import { describe, expect, it } from 'vitest';
import type { AppState } from './backend.types';
import {
  createTestMod,
  createTestState,
  epicGame,
  otherGame,
  steamGame,
} from './backend.test-data';
import { describeLaunchReadiness } from './launch-readiness';

describe('describeLaunchReadiness', () => {
  it('counts only mods that would change the game', () => {
    const unsupported = createTestMod('b');
    unsupported.plan.strategy = 'unsupported';
    const state = createTestState([createTestMod('a'), unsupported, createTestMod('c')]);
    state.profiles[0].mods[2].enabled = false;

    expect(describeLaunchReadiness(state)).toEqual({
      canStartModded: true,
      canStartVanilla: true,
      message: '1 mod will be active in the Steam game.',
      needsSettings: false,
      needsReshade: false,
    });
  });

  it('still allows vanilla when no mod is active', () => {
    const readiness = describeLaunchReadiness(createTestState());
    expect(readiness.canStartModded).toBe(false);
    expect(readiness.canStartVanilla).toBe(true);
    expect(readiness.message).toContain('No active mods');
  });

  it('explains a game problem and points at Settings', () => {
    const state = createTestState([], { gameReady: false, gameProblem: 'initial.pak is missing' });
    expect(describeLaunchReadiness(state)).toMatchObject({
      canStartVanilla: false,
      message: 'initial.pak is missing',
      needsSettings: true,
    });
  });

  it('asks for a restore before anything else', () => {
    const state = createTestState([createTestMod('a')], { needsRestore: true });
    expect(describeLaunchReadiness(state)).toMatchObject({
      canStartModded: false,
      canStartVanilla: false,
    });
  });

  it('names the game that still has mods, whichever is active', () => {
    const state = createTestState([], {
      needsRestore: true,
      installations: [steamGame, epicGame],
      session: { phase: 'idle', modded: false, message: '', game: 'Epic', phrase: 'the Epic game' },
    });
    expect(describeLaunchReadiness(state).message).toContain('the Epic game');
  });

  it('does not say that the game has mods when only the Mods folder is left', () => {
    const state = createTestState([], { needsRestore: true, onlyModsFolderLeft: true });
    const { message, canStartVanilla } = describeLaunchReadiness(state);
    expect(message).toBe(
      'The Steam game is back to normal, but the Mods folder still has mods from the last session.',
    );
    expect(canStartVanilla).toBe(false);
  });

  it('names a copy without a store by its folder', () => {
    const state = createTestState([createTestMod('a')], {
      installations: [steamGame, otherGame],
      activeInstallationId: otherGame.id,
    });
    expect(describeLaunchReadiness(state).message).toBe(
      '1 mod will be active in the game in D:\\Copy.',
    );
  });

  it('asks for a choice while no installation is active', () => {
    const state = createTestState([], {
      installations: [steamGame, epicGame],
      activeInstallationId: '',
      gameReady: false,
    });
    expect(describeLaunchReadiness(state)).toMatchObject({
      canStartVanilla: false,
      message: 'Choose the game to play first.',
    });
  });

  it('refuses to start modded while the game has an update', () => {
    for (const gameUpdate of ['waiting', 'running'] as const) {
      const state = createTestState([createTestMod('a')], { gameUpdate });
      const readiness = describeLaunchReadiness(state);
      expect(readiness).toMatchObject({ canStartModded: false, canStartVanilla: true });
      expect(readiness.message).toContain('update');
    }
  });

  it('blocks both launches during a session, whatever else is wrong', () => {
    const state = createTestState([createTestMod('a')], {
      gameReady: false,
      session: {
        phase: 'restoring',
        modded: true,
        message: '',
        game: 'Steam',
        phrase: 'the Steam game',
      },
    });
    expect(describeLaunchReadiness(state)).toEqual({
      canStartModded: false,
      canStartVanilla: false,
      message: 'Restoring the Steam game',
      needsSettings: false,
      needsReshade: false,
    });
  });

  it('starts without the ReShade that an add-on needs, but says so', () => {
    const readinessFor = (reshadeProblem: AppState['reshadeProblem']) =>
      describeLaunchReadiness(createTestState([createTestMod('a')], { reshadeProblem }));

    const missing = readinessFor({ kind: 'missing', mods: ['Mud &amp; HUD'] });
    expect(missing).toMatchObject({ canStartModded: true, needsReshade: true });
    expect(missing.message).toBe(
      '1 mod will be active in the Steam game. “Mud & HUD” will do nothing: there is no ReShade in the game folder. Install the version with full add-on support.',
    );

    const normal = readinessFor({ kind: 'normalBuild', mods: ['HUD', 'Luma'] });
    expect(normal.message).toContain(
      '“HUD” and “Luma” will do nothing: the ReShade in the game folder is the normal version, which loads no add-ons.',
    );
    expect(readinessFor({ kind: 'missing', mods: ['A', 'B', 'C'] }).message).toContain(
      '“A” and 2 other mods will do nothing',
    );
  });

  it('does not ask for ReShade while modded cannot be started', () => {
    const reshadeProblem = { kind: 'missing', mods: ['HUD'] } as const;
    const state = createTestState([createTestMod('a')], { reshadeProblem, gameUpdate: 'waiting' });
    expect(describeLaunchReadiness(state).needsReshade).toBe(false);
  });
});
