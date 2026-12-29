import { describe, expect, it } from 'vitest';
import { AppStateStore } from './app-state.store';
import { TestBridge, createStore, deferred } from './backend.test-bridge';
import { createTestState, epicGame, steamGame } from './backend.test-data';
import {
  createTestCopy,
  createTestSaves,
  createTestStatus,
  epicSaves,
  localTime,
  steamSaves,
} from './backend.test-saves';
import type { GoingBack, SaveList, SavesStatus } from './backend.types';
import { SavesStore } from './saves.store';

const goingBack: GoingBack = {
  phase: 'waitingForGame',
  copyId: 'a',
  slot: 2,
  madeAt: localTime(28, 16, 44),
  map: 'Black River',
  message: 'Quit the game now.',
  canCancel: true,
};

function setUp(list: SaveList = createTestSaves([createTestCopy('a')])) {
  const backend = new TestBridge()
    .on('list_saves', () => list)
    .on('saves_status', () => createTestStatus(1));
  const app = createStore(AppStateStore, backend).store;
  return {
    app,
    backend,
    ...createStore(SavesStore, backend, [{ provide: AppStateStore, useValue: app }]),
  };
}

/** Lets the answers to an event arrive. */
const settle = () => new Promise((resolve) => setTimeout(resolve));

describe('SavesStore', () => {
  it('knows the status without the page, and does not ask for the list', async () => {
    const { backend, store } = setUp();
    backend.on('saves_status', () => createTestStatus(1, { goingBack }));
    await store.start();
    expect(store.goingBack()).toEqual(goingBack);
    backend.emit('saves-changed', createTestStatus(2));
    await settle();
    expect(store.goingBack()).toBeNull();
    expect(backend.callsTo('list_saves')).toEqual([]);
  });

  it('listens only once', async () => {
    const { backend, store } = setUp();
    await Promise.all([store.start(), store.start()]);
    await store.open();
    backend.emit('saves-changed', createTestStatus(2));
    await settle();
    expect(backend.callsTo('list_saves')).toHaveLength(2);
  });

  it('ignores a status that is older than what it knows', async () => {
    const { backend, store } = setUp();
    const slow = deferred<SavesStatus>();
    backend.on('saves_status', () => slow.promise);
    const started = store.start();
    await settle();
    backend.emit('saves-changed', createTestStatus(5, { goingBack }));
    slow.resolve(createTestStatus(4));
    await started;
    expect(store.goingBack()).toEqual(goingBack);
  });

  it('asks for the list while the page is open, and no longer after that', async () => {
    const { backend, store } = setUp();
    await store.start();
    await store.open();
    expect(backend.callsTo('list_saves')).toEqual([{ folderId: null }]);
    expect(store.list()?.copies).toHaveLength(1);
    backend.emit('saves-changed', createTestStatus(2));
    await settle();
    expect(backend.callsTo('list_saves')).toHaveLength(2);
    store.close();
    backend.emit('saves-changed', createTestStatus(3));
    await settle();
    expect(backend.callsTo('list_saves')).toHaveLength(2);
  });

  it('ignores a list that comes too late', async () => {
    const { backend, store } = setUp();
    await store.start();
    const slow = deferred<SaveList>();
    backend.on('list_saves', () => slow.promise);
    const opened = store.open();
    backend.on('list_saves', () => createTestSaves([createTestCopy('new')]));
    backend.emit('saves-changed', createTestStatus(2));
    await settle();
    slow.resolve(createTestSaves([createTestCopy('old')]));
    await opened;
    expect(store.list()?.copies.map((copy) => copy.id)).toEqual(['new']);
  });

  it.each([true, false])(
    'waits for the newest list if one overtakes another (%s)',
    async (isFine) => {
      const { backend, store } = setUp();
      await store.start();
      await store.open();
      const [first, second] = [deferred<SaveList>(), deferred<SaveList>()];
      const answers = [first, second];
      backend.on('list_saves', () => answers.shift()?.promise);
      let result: boolean | undefined;
      const refreshed = store.refresh().then((isFresh) => (result = isFresh));
      backend.emit('saves-changed', createTestStatus(2));
      first.resolve(createTestSaves([createTestCopy('old')]));
      await settle();
      expect(result).toBeUndefined();
      if (isFine) {
        second.resolve(createTestSaves([createTestCopy('new')]));
      } else {
        second.reject('No.');
      }
      await refreshed;
      expect(result).toBe(isFine);
      expect(store.list()?.copies[0].id).toBe(isFine ? 'new' : 'a');
    },
  );

  it('has no fresh list once the page is closed', async () => {
    const { store } = setUp();
    const opened = store.open();
    store.close();
    expect(await opened).toBe(false);
  });

  it('shows a failed first load on the page, and later ones as a notice', async () => {
    const { backend, store, notifications } = setUp();
    backend.on('list_saves', () => Promise.reject('The folder cannot be read.'));
    await store.open();
    expect(store.listError()).toBe('The folder cannot be read.');
    expect(notifications.notifications()).toEqual([]);

    backend.on('list_saves', () => createTestSaves());
    await store.refresh();
    expect(store.listError()).toBe('');
    expect(store.list()).not.toBeNull();

    backend.on('list_saves', () => Promise.reject('The folder cannot be read.'));
    await store.refresh();
    expect(store.list()).not.toBeNull();
    expect(store.listError()).toBe('');
    expect(notifications.notifications()).toHaveLength(1);
  });

  it('stays with a chosen game, unless the active one changes', async () => {
    const { app, backend, store } = setUp();
    backend.on('list_saves', ({ folderId }: { folderId: string | null }) =>
      createTestSaves([], {
        folders: [steamSaves, epicSaves],
        folderId: folderId ?? steamSaves.id,
      }),
    );
    const both = createTestState([], { installations: [steamGame, epicGame] });
    backend.on('get_state', () => both);
    await app.load();
    await store.start();
    await store.open();
    expect(await store.chooseFolder(epicSaves.id)).toBe(true);
    backend.emit('saves-changed', createTestStatus(2));
    // Something else has changed.
    backend.emit('state-changed', { ...both, revision: 1 });
    await settle();
    expect(store.list()?.folderId).toBe(epicSaves.id);

    backend.emit('state-changed', { ...both, activeInstallationId: epicGame.id, revision: 2 });
    await settle();
    expect(backend.callsTo('list_saves').at(-1)).toEqual({ folderId: null });
  });

  it('asks again when the profile changes, as the warnings about mods depend on it', async () => {
    const { app, backend, store } = setUp();
    const state = createTestState();
    backend.on('get_state', () => state);
    await app.load();
    await store.start();
    await store.open();
    backend.emit('state-changed', { ...state, revision: 9 });
    await settle();
    expect(backend.callsTo('list_saves')).toHaveLength(1);
    backend.emit('state-changed', { ...state, activeProfileId: 'other', revision: 10 });
    await settle();
    expect(backend.callsTo('list_saves')).toHaveLength(2);
  });

  it('keeps the game that is shown if another one cannot be listed', async () => {
    const { backend, store, notifications } = setUp();
    await store.open();
    backend.on('list_saves', () => Promise.reject('No.'));
    expect(await store.chooseFolder(epicSaves.id)).toBe(false);
    expect(notifications.notifications()).toHaveLength(1);
    backend.on('list_saves', () => createTestSaves());
    await store.refresh();
    expect(backend.callsTo('list_saves').at(-1)).toEqual({ folderId: null });
  });

  it('goes back, cancels and dismisses, and follows the answers', async () => {
    const { backend, store } = setUp();
    const notice = { isError: false, message: 'Done.', canStart: true };
    backend
      .on('go_back_to_save', () => createTestStatus(2, { goingBack }))
      .on('cancel_going_back', () => createTestStatus(3, { notice }))
      .on('dismiss_save_notice', () => createTestStatus(4));
    expect(await store.goBack('a')).toBe(true);
    expect(backend.callsTo('go_back_to_save')).toEqual([{ id: 'a' }]);
    expect(store.goingBack()).toEqual(goingBack);
    await store.cancelGoingBack();
    expect(store.goingBack()).toBeNull();
    expect(store.notice()).toEqual(notice);
    await store.dismissNotice();
    expect(store.notice()).toBeNull();
  });

  it('copies, names and deletes copies, and shows the result', async () => {
    const { backend, store } = setUp();
    backend
      .on('copy_last_save', () => 'last')
      .on('name_save_copy', () => null)
      .on('delete_save_copy', () => null);
    await store.open();
    expect(await store.copyLast('steam-7', 2)).toBe('last');
    expect(backend.callsTo('copy_last_save')).toEqual([{ folderId: 'steam-7', slot: 2 }]);
    expect(backend.callsTo('list_saves')).toHaveLength(2);
    expect(await store.nameCopy('a', '')).toBe(true);
    expect(backend.callsTo('name_save_copy')).toEqual([{ id: 'a', name: '' }]);
    expect(await store.deleteCopy('a')).toBe(true);
    expect(backend.callsTo('list_saves')).toHaveLength(4);
  });

  it('gives up going back', async () => {
    const { backend, store } = setUp();
    backend.on('give_up_going_back', () => null);
    expect(await store.giveUpGoingBack()).toBe(true);
    expect(backend.callsTo('give_up_going_back')).toHaveLength(1);
  });

  it('turns every failure into a notice', async () => {
    const { store, notifications } = setUp();
    expect(await store.goBack('a')).toBe(false);
    expect(await store.deleteCopy('a')).toBe(false);
    expect(await store.copyLast('steam-7', 2)).toBeNull();
    expect(await store.giveUpGoingBack()).toBe(false);
    const kinds = notifications.notifications().map((entry) => entry.kind);
    expect(kinds).toEqual(['error', 'error', 'error', 'error']);
    expect(store.isPending('go_back_to_save')).toBe(false);
  });

  it('asks for the ways to start with the game, and changes one', async () => {
    const { backend, store } = setUp();
    const autoStart = { steamLaunchOption: 'cmd', isStartedWithWindows: false, epicStarters: [] };
    backend
      .on('auto_start', () => autoStart)
      .on('start_with_windows', ({ enabled }: { enabled: boolean }) => ({
        ...autoStart,
        isStartedWithWindows: enabled,
      }));
    await store.loadAutoStart();
    expect(store.autoStart()).toEqual(autoStart);
    await store.setStartWithWindows(true);
    expect(store.autoStart()?.isStartedWithWindows).toBe(true);
  });

  it('switches the start with a game from Epic', async () => {
    const { backend, store } = setUp();
    backend.on('start_with_game', ({ isWanted }: { isWanted: boolean }) => ({
      steamLaunchOption: '',
      isStartedWithWindows: false,
      epicStarters: [{ installationId: 'epic', name: 'Epic', isOn: isWanted, problem: '' }],
    }));
    expect(await store.setStartWithGame('epic', true)).toBe(true);
    expect(backend.callsTo('start_with_game')).toEqual([
      { installationId: 'epic', isWanted: true },
    ]);
    expect(store.autoStart()?.epicStarters[0].isOn).toBe(true);
  });
});
