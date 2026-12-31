import { computed } from '@angular/core';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TestBridge, createStore, deferred, stubLocalStorage } from './backend.test-bridge';
import { createTestMod, createTestState, epicGame, steamGame } from './backend.test-data';
import type { AppState, Settings, TaskProgress } from './backend.types';
import { AppStateStore } from './app-state.store';

const initial = createTestState([createTestMod('a'), createTestMod('b'), createTestMod('c')]);

const progress = (patch: Partial<TaskProgress>): TaskProgress => ({
  key: 'modio-7',
  label: 'Mod',
  phase: 'downloading',
  received: 1,
  total: 2,
  error: '',
  ...patch,
});

async function setUp(state: AppState = initial) {
  const backend = new TestBridge().on('get_state', () => state);
  const { store, notifications } = createStore(AppStateStore, backend);
  await store.load();
  return { backend, store, notifications };
}

const order = (store: AppStateStore) => store.installedMods().map((item) => item.key);
const messages = (notifications: { notifications(): readonly { message: string }[] }) =>
  notifications.notifications().map((entry) => entry.message);

describe('AppStateStore', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    stubLocalStorage();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('loads the state and then follows the backend', async () => {
    const { backend, store } = await setUp();
    expect(store.activeProfile()?.name).toBe('Default');

    backend.emit('state-changed', {
      ...initial,
      session: {
        phase: 'running',
        modded: true,
        message: '',
        game: 'Steam',
        phrase: 'the Steam game',
      },
    });
    expect(store.isLocked()).toBe(true);
  });

  it('reports a failed load and can try again without listening twice', async () => {
    const backend = new TestBridge();
    const { store } = createStore(AppStateStore, backend);
    await store.load();
    expect(store.loadError()).toBe('No handler for get_state');

    backend.on('get_state', () => initial);
    await store.load();
    expect(store.loadError()).toBe('');
    expect(store.state()).toBe(initial);
  });

  it('turns a rejected command into a notification', async () => {
    const { backend, store, notifications } = await setUp();
    backend.on('set_mod_enabled', () => Promise.reject('The disk is full'));

    expect(await store.setModEnabled('a', false)).toBe(false);
    expect(messages(notifications)).toEqual(['The disk is full']);
    expect(store.state()).toBe(initial);
  });

  it('reorders at once and undoes it if the backend refuses', async () => {
    const { backend, store } = await setUp();
    const answer = deferred<AppState>();
    backend.on('move_mod', () => answer.promise);

    const move = store.moveMod('a', 2);
    expect(order(store)).toEqual(['b', 'c', 'a']);
    expect(backend.callsTo('move_mod')).toEqual([{ key: 'a', toIndex: 2 }]);

    answer.reject('Nope');
    expect(await move).toBe(false);
    expect(order(store)).toEqual(['a', 'b', 'c']);
  });

  it('keeps both of two quick settings changes', async () => {
    const { backend, store } = await setUp();
    let saved = initial;
    backend.on('update_settings', async ({ settings }: { settings: Settings }) => {
      saved = { ...saved, settings };
      return saved;
    });

    await Promise.all([
      store.updateSettings({ smartMerge: false }),
      store.updateSettings({ launchMode: 'direct' }),
    ]);
    expect(store.state()?.settings).toMatchObject({ smartMerge: false, launchMode: 'direct' });
  });

  it('does not save the folders of one game over those of the next', async () => {
    const { backend, store } = await setUp();
    const onEpic: AppState = {
      ...initial,
      installations: [steamGame, epicGame],
      activeInstallationId: epicGame.id,
      settings: { ...initial.settings, store: 'epic', installPath: epicGame.installPath },
    };
    const switched = deferred<AppState>();
    backend.on('select_installation', () => switched.promise);
    backend.on('update_settings', ({ settings }: { settings: Settings }) => ({
      ...onEpic,
      settings,
    }));

    const both = Promise.all([
      store.selectInstallation(epicGame.id),
      store.updateSettings({ smartMerge: false }),
    ]);
    switched.resolve(onEpic);
    expect(await both).toEqual([true, true]);
    expect(backend.callsTo('update_settings')).toEqual([
      { settings: { ...onEpic.settings, smartMerge: false } },
    ]);
  });

  it('starts the game only once a switch before it is through', async () => {
    const { backend, store } = await setUp({ ...initial, installations: [steamGame, epicGame] });
    const onEpic = {
      ...initial,
      installations: [steamGame, epicGame],
      activeInstallationId: epicGame.id,
    };
    const searched = deferred<AppState>();
    backend.on('detect_games', () => searched.promise);
    backend.on('select_installation', () => onEpic);
    backend.on('launch_game', () => onEpic);
    const all = [store.detectGames(), store.selectInstallation(epicGame.id), store.launch(true)];
    expect(store.isPending('launch_game'), 'the buttons are off meanwhile').toBe(true);
    await Promise.resolve();
    expect(backend.callsTo('launch_game')).toEqual([]);
    searched.resolve({ ...initial, installations: [steamGame, epicGame] });
    expect(await Promise.all(all)).toEqual([true, true, true]);
    expect(backend.calls.map((call) => call.name).slice(-3)).toEqual([
      'detect_games',
      'select_installation',
      'launch_game',
    ]);
    expect(store.isPending('launch_game')).toBe(false);
  });

  it('does not start the other game when the switch before it is refused', async () => {
    const { backend, store, notifications } = await setUp({
      ...initial,
      installations: [steamGame, epicGame],
    });
    backend.on('select_installation', () => Promise.reject('The folder is gone.'));
    backend.on('launch_game', () => initial);
    const switched = store.selectInstallation(epicGame.id);
    const launched = store.launch(true);
    expect(await switched).toBe(false);
    expect(await launched).toBe(false);
    expect(backend.callsTo('launch_game')).toEqual([]);
    expect(store.isPending('launch_game')).toBe(false);
    expect(messages(notifications)).toContain('The folder is gone.');
    // Pressed again, it is the player's choice.
    expect(await store.launch(true)).toBe(true);
  });

  it('announces a game that appears, but only once', async () => {
    const { backend, store, notifications } = await setUp();
    const found = { ...initial, installations: [steamGame, epicGame] };
    backend.on('detect_games', () => found);
    expect(await store.detectGames()).toBe(true);
    backend.emit('state-changed', found);
    expect(messages(notifications)).toEqual([
      'SnowRunner was also found on Epic. Switch above the profile.',
    ]);

    const restarted = await setUp(found);
    expect(messages(restarted.notifications)).toEqual([]);
  });

  it('tracks a task until it is done', async () => {
    const { backend, store } = await setUp();
    backend.emit('progress', progress({}));
    expect(store.isPending('modio-7')).toBe(true);

    backend.emit('progress', progress({ phase: 'done' }));
    expect(store.isPending('modio-7')).toBe(false);
    expect(store.tasks().size).toBe(0);
  });

  it('keeps a failed task to show, and clears it on a retry', async () => {
    const { backend, store } = await setUp();
    backend.emit('progress', progress({ phase: 'failed', error: 'Offline' }));
    expect(store.isPending('modio-7')).toBe(false);
    expect(store.tasks().get('modio-7')?.error).toBe('Offline');

    backend.on('install_modio', () => initial);
    await store.installMod(7);
    expect(store.tasks().size).toBe(0);
  });

  it('does not leave a task spinning after its command ends', async () => {
    const { backend, store } = await setUp();
    backend.on('install_modio', () => {
      backend.emit('progress', progress({}));
      throw 'Cancelled';
    });
    await store.installMod(7);
    expect(store.isPending('modio-7')).toBe(false);
  });

  it('updates a profile from a shared one, and restores a copy', async () => {
    const { backend, store } = await setUp();
    const result = { installed: ['a'], leftOff: [], failed: [] };
    backend.on('update_profile', () => result).on('restore_profile', () => result);
    backend.on('list_profile_copies', () => []);

    expect(await store.updateProfile('SNOWMAN1:x', 'p1', 'merge', ['a'])).toBe(true);
    expect(backend.callsTo('update_profile')).toEqual([
      { code: 'SNOWMAN1:x', id: 'p1', way: 'merge', drop: ['a'] },
    ]);
    expect(await store.listProfileCopies()).toEqual([]);
    expect(await store.restoreProfile('1-p1', 'Again')).toBe(true);
    expect(backend.callsTo('restore_profile')).toEqual([{ copy: '1-p1', name: 'Again' }]);
    expect(store.reports().map(({ title }) => title)).toEqual([
      'Update profile',
      'Restore profile',
    ]);
  });

  it('refreshes the state after a command that returns a report', async () => {
    const { backend, store } = await setUp();
    const updated = createTestState([createTestMod('new')]);
    const result = { installed: ['new'], leftOff: [], failed: [] };
    backend.on('update_all', () => result);
    backend.on('get_state', () => updated);

    expect(await store.updateAllMods()).toBe(true);
    await store.importGameMods();
    expect(store.reports()).toEqual([{ title: 'Update all mods', result }]);
    await store.updateAllMods();
    expect(store.reports()).toHaveLength(2);
    store.closeReport();
    store.closeReport();
    expect(store.reports()).toEqual([]);
    expect(store.state()).toBe(updated);
  });

  it('points out options after a first install, but not after an update', async () => {
    const { backend, store, notifications } = await setUp();
    const mod = createTestMod('modio-7', { modioId: 7 });
    mod.plan.components = [
      {
        id: 'mud',
        label: 'Mud',
        kind: 'addon',
        group: '',
        strategy: 'pakOverlay',
        defaultOn: false,
        fileCount: 1,
        targets: [],
      },
    ];
    backend.on('install_modio', () => createTestState([mod]));

    await store.installMod(7);
    expect(messages(notifications)).toEqual([expect.stringContaining('has options')]);
    vi.advanceTimersByTime(20_000);
    await store.installMod(7);
    expect(messages(notifications)).toEqual([]);
  });

  it('does not count pinned mods as updates', async () => {
    const state = createTestState([
      createTestMod('a', { updateAvailable: true }),
      createTestMod('b', { updateAvailable: true }),
    ]);
    state.profiles[0].mods[0].pinned = true;
    const { store } = await setUp(state);
    expect(store.updateCount()).toBe(1);
  });

  it('shows progress of a chosen version under the key of its mod', async () => {
    const { backend, store, notifications } = await setUp();
    const answer = deferred<AppState>();
    backend.on('install_version', () => answer.promise);
    const install = store.installVersion(7, { fileId: 3, version: '0.9' });
    expect(store.isPending('modio-7')).toBe(true);
    expect(backend.callsTo('install_version')).toEqual([{ modioId: 7, fileId: 3, version: '0.9' }]);
    answer.resolve(initial);
    expect(await install).toBe(true);
    expect(store.isPending('modio-7')).toBe(false);

    // The dialog that asked shows why there is no list.
    expect(await store.listVersions(7)).toEqual({
      versions: [],
      problem: 'No handler for mod_versions',
    });
    expect(messages(notifications)).toEqual([]);
  });

  it('offers a profile file that was opened from Explorer', async () => {
    const { backend, store } = await setUp();
    backend.on('take_opened_profile', () => 'SNOWMAN1:abc');
    backend.emit('profile-opened', null);
    await vi.waitFor(() => expect(store.importRequest()).toBe('SNOWMAN1:abc'));
    store.closeImport();
    expect(store.importRequest()).toBeNull();

    const requests = vi.fn(() => store.importRequest());
    const latest = computed(requests);
    store.openImport('SNOWMAN1:abc');
    latest();
    store.openImport('SNOWMAN1:abc');
    latest();
    expect(requests, 'the same file again is a new request').toHaveBeenCalledTimes(2);
  });

  it('announces how a session ended', async () => {
    const { backend, store, notifications } = await setUp({
      ...initial,
      session: {
        phase: 'restoring',
        modded: true,
        message: '',
        game: 'Steam',
        phrase: 'the Steam game',
      },
    });
    backend.emit('state-changed', {
      ...initial,
      session: {
        phase: 'idle',
        modded: false,
        message: 'Game files restored',
        game: 'Steam',
        phrase: 'the Steam game',
      },
    });
    expect(store.isLocked()).toBe(false);
    expect(messages(notifications)).toEqual(['Game files restored']);

    vi.advanceTimersByTime(10_000);
    expect(messages(notifications)).toEqual([]);
  });
});
