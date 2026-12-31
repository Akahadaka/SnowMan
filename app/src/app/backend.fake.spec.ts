import { describe, expect, it } from 'vitest';
import { createFakeBridges } from './backend.fake';
import { describePhase } from './launch-readiness';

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

  it('names what it restores until that is done, like the backend', async () => {
    const backend = start('untidy');
    const titles: string[] = [];
    await backend.listenTo('state-changed', (state) => {
      if (state.session.phase === 'restoring') {
        titles.push(describePhase(state));
      }
    });
    const restored = await backend.invokeCommand('restore_game');
    expect(titles).toEqual(['Restoring the Mods folder']);
    expect(restored).toMatchObject({ needsRestore: false, onlyModsFolderLeft: false });
  });

  it('lets a new player browse without a key', async () => {
    const backend = start('empty');
    const { account } = await backend.invokeCommand('get_state');
    expect(account).toEqual({ signedIn: false, email: '', hasApiKey: false });
    expect((await backend.invokeCommand('sync_catalog')).count).toBeGreaterThan(0);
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
    expect(session).toMatchObject({ phase: 'waiting', game: 'Steam', phrase: 'the Steam game' });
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

  it('words its games like the backend', async () => {
    const state = await start('copies').invokeCommand('get_state');
    const [steam, second, copy] = state.installations;
    expect([steam.name, steam.phrase]).toEqual([
      `Steam (${steam.installPath})`,
      `the Steam game in ${steam.installPath}`,
    ]);
    expect(second.store).toBe('steam');
    expect([copy.name, copy.phrase]).toEqual([
      `Other (${copy.installPath})`,
      `the game in ${copy.installPath}`,
    ]);
    expect(state.session.phrase).toBe(steam.phrase);
  });

  it('follows a game that was moved, and nothing else changes', async () => {
    const backend = start('');
    const folder = { installPath: 'D:\\Games\\SnowRunner', store: 'other' } as const;
    const added = await backend.invokeCommand('add_installation', folder);
    const [found, byHand] = added.installations;
    const installPath = 'E:\\Games\\SnowRunner';
    const move = (id: string) =>
      backend.invokeCommand('change_installation_folder', { id, installPath });
    const moved = await move(byHand.id);
    expect(moved.installations[1]).toMatchObject({ id: byHand.id, store: 'other', installPath });
    expect(moved.settings).toEqual({ ...added.settings, installPath });
    await expect(move(found.id)).rejects.toContain('by itself');
  });

  it('imports a file as a new mod or in the place of another one', async () => {
    const backend = start('');
    const path = 'C:\\Downloads\\Hud 2.zip';
    const page = 'https://nexusmods.com/snowrunner/mods/81?tab=files';
    const before = await backend.invokeCommand('get_state');
    const old = before.library.find((mod) => mod.modioId === 0);
    const look = await backend.invokeCommand('inspect_import', { path, page });
    expect(look).toEqual({ name: 'Hud 2', pageError: '', sameName: [], samePage: [old?.key] });

    const params = { path, replaces: old?.key ?? '', page: '' };
    const replaced = await backend.invokeCommand('import_local', params);
    expect(replaced.library).toHaveLength(before.library.length);
    expect(replaced.library.at(-1)).toMatchObject({ name: 'Hud 2', page: old?.page });

    const added = await backend.invokeCommand('import_local', { path, replaces: null, page });
    expect(added.library.at(-1)?.name).toBe('Hud 2 (2)');
    await expect(
      backend.invokeCommand('set_mod_page', { key: old?.key ?? '', page: 'nexus' }),
    ).rejects.toContain('Nexus');
  });

  it('finds the game after a start without it', async () => {
    const backend = start('setup');
    expect((await backend.invokeCommand('get_state')).installations).toEqual([]);
    const found = await backend.invokeCommand('detect_games');
    expect(found.installations).toHaveLength(2);
    expect(found.activeInstallationId).toBe('');
  });
});
