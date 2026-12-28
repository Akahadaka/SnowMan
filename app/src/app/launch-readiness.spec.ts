import { describe, expect, it } from 'vitest';
import { createTestMod, createTestState } from './backend.test-data';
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
      message: '1 mod will be active.',
      needsSettings: false,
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
      session: { phase: 'restoring', modded: true, message: '' },
    });
    expect(describeLaunchReadiness(state)).toEqual({
      canStartModded: false,
      canStartVanilla: false,
      message: 'Restoring game files',
      needsSettings: false,
    });
  });
});
