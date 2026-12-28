import { describe, expect, it } from 'vitest';
import { createFakeBridges } from './backend.fake';

const start = (scenario: string) => createFakeBridges(scenario).backend;

describe('the development fake', () => {
  it('has two installations, each with its own folder and last profile', async () => {
    const backend = start('two');
    const before = await backend.invokeCommand('get_state');
    expect(before.installations.map((game) => game.name)).toEqual(['Steam', 'Epic']);
    const [steam, epic] = before.installations;
    expect(before.activeInstallationId).toBe(steam.id);

    const switched = await backend.invokeCommand('select_installation', { id: epic.id });
    expect(switched.settings).toMatchObject({ store: 'epic', installPath: epic.installPath });
    expect(switched.session.game).toBe('Epic');
    expect(switched.activeProfileId, 'the first time, the profile stays').toBe('default');

    await backend.invokeCommand('select_profile', { id: 'coop' });
    const back = await backend.invokeCommand('select_installation', { id: steam.id });
    expect(back.activeProfileId).toBe('default');
    expect(back.settings).toEqual(before.settings);
  });

  it('waits for a choice', async () => {
    const backend = start('choose');
    const state = await backend.invokeCommand('get_state');
    expect(state.activeInstallationId).toBe('');
    expect(state.gameReady).toBe(false);
    const [, epic] = state.installations;
    const chosen = await backend.invokeCommand('select_installation', { id: epic.id });
    expect(chosen.gameReady).toBe(true);
  });

  it('refuses to switch while the Mods folder waits', async () => {
    const backend = start('waiting');
    const { session, installations } = await backend.invokeCommand('get_state');
    expect(session).toMatchObject({ phase: 'waiting', game: 'Steam' });
    await expect(
      backend.invokeCommand('select_installation', { id: installations[1].id }),
    ).rejects.toContain('Wait');
  });

  it('adds a folder once and removes only what was added', async () => {
    const backend = start('');
    const folder = { installPath: 'D:\\Games\\SnowRunner', store: 'other' } as const;
    await backend.invokeCommand('add_installation', folder);
    const added = await backend.invokeCommand('add_installation', folder);
    expect(added.installations).toHaveLength(2);
    const [found, byHand] = added.installations;
    expect(added.activeInstallationId).toBe(byHand.id);

    const left = await backend.invokeCommand('remove_installation', { id: byHand.id });
    expect(left.activeInstallationId).toBe(found.id);
    await expect(
      backend.invokeCommand('remove_installation', { id: found.id }),
    ).rejects.toBeTruthy();
  });

  it('finds the game after a start without it', async () => {
    const backend = start('setup');
    expect((await backend.invokeCommand('get_state')).installations).toEqual([]);
    const found = await backend.invokeCommand('detect_games');
    expect(found.installations).toHaveLength(2);
    expect(found.activeInstallationId).toBe('');
  });
});
