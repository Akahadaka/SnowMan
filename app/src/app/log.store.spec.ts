import { describe, expect, it } from 'vitest';
import { AppStateStore } from './app-state.store';
import { TestBridge, createStore, deferred } from './backend.test-bridge';
import { createTestState, epicGame, steamGame } from './backend.test-data';
import type { LogFile, LogText } from './backend.types';
import { LogStore } from './log.store';

const file = (id: string, patch: Partial<LogFile> = {}): LogFile => ({
  id,
  name: `${id}.log`,
  source: 'mod',
  mods: [],
  size: 10,
  modified: 100,
  ...patch,
});
const text = (value: string): LogText => ({ text: value, isTruncated: false });

function setUp(files: LogFile[]) {
  const backend = new TestBridge()
    .on('list_logs', () => [...files])
    .on('read_log', ({ id }: { id: string }) => text(`text of ${id}`));
  const app = createStore(AppStateStore, backend).store;
  return {
    app,
    backend,
    ...createStore(LogStore, backend, [{ provide: AppStateStore, useValue: app }]),
  };
}

describe('LogStore', () => {
  it('opens the newest log that says something', async () => {
    const { store } = setUp([
      file('old', { modified: 1 }),
      file('empty', { modified: 300, size: 0 }),
      file('new', { modified: 200, source: 'game' }),
    ]);
    await store.refresh();
    expect(store.selected()?.id).toBe('new');
    expect(store.content()?.text).toBe('text of new');
    expect(store.emptyCount()).toBe(1);
  });

  it('groups the logs by source, the newest first, without empty ones', async () => {
    const { store } = setUp([
      file('game', { source: 'game' }),
      file('a', { modified: 1 }),
      file('b', { modified: 2 }),
      file('empty', { size: 0 }),
      file('own', { source: 'snowman' }),
    ]);
    await store.refresh();
    expect(store.groups().map((group) => [group.source, group.files.map((f) => f.id)])).toEqual([
      ['mod', ['b', 'a']],
      ['snowman', ['own']],
      ['game', ['game']],
    ]);
  });

  it('reads a log again only when it has changed', async () => {
    const files = [file('a')];
    const { backend, store } = setUp(files);
    await store.refresh();
    await store.refresh();
    expect(backend.callsTo('read_log')).toHaveLength(1);

    files[0] = file('a', { size: 20 });
    backend.on('read_log', () => text('longer'));
    await store.refresh();
    expect(store.content()?.text).toBe('longer');
  });

  it('keeps the chosen log when another one becomes newer', async () => {
    const files = [file('a', { modified: 2 }), file('b', { modified: 1 })];
    const { store } = setUp(files);
    await store.refresh();
    files[1] = file('b', { modified: 3 });
    await store.refresh();
    expect(store.selected()?.id).toBe('a');
  });

  it('ignores the answer for a log that is no longer chosen', async () => {
    const { backend, store } = setUp([file('a', { modified: 200 }), file('b')]);
    await store.refresh();
    const slow = deferred<LogText>();
    backend.on('read_log', ({ id }: { id: string }) => (id === 'b' ? slow.promise : text('a')));
    const first = store.select('b');
    await store.select('a');
    slow.resolve(text('b'));
    await first;
    expect(store.selected()?.id).toBe('a');
    expect(store.content()?.text).toBe('a');
  });

  it('shows why a log cannot be read, and tries again', async () => {
    const { backend, store, notifications } = setUp([file('a')]);
    backend.on('read_log', () => {
      throw 'The log is in use.';
    });
    await store.refresh();
    expect(store.readError()).toBe('The log is in use.');
    expect(notifications.notifications()).toEqual([]);

    backend.on('read_log', () => text('now'));
    await store.refresh();
    expect(store.readError()).toBe('');
    expect(store.content()?.text).toBe('now');
  });

  it('stays with a log that moves, as ReShade.log does when a session ends', async () => {
    const files = [file('bin', { name: 'ReShade.log' }), file('own', { source: 'snowman' })];
    const { store } = setUp(files);
    await store.select('bin');
    await store.refresh();
    files[0] = file('kept', { name: 'ReShade.log', modified: 100 });
    files[1] = file('own', { source: 'snowman', modified: 900 });
    await store.refresh();
    expect(store.selected()?.id).toBe('kept');
    expect(store.content()?.text).toBe('text of kept');
  });

  it('does not take the log of another game for one that has moved', async () => {
    const files = [file('steam', { name: 'WalkMode.log' }), file('own', { source: 'snowman' })];
    const { app, backend, store } = setUp(files);
    const both = createTestState([], { installations: [steamGame, epicGame], revision: 1 });
    backend.on('get_state', () => both);
    await app.load();
    await store.refresh();
    await store.select('steam');
    expect(store.game()).toBe('the Steam game');

    backend.emit('state-changed', {
      ...both,
      activeInstallationId: epicGame.id,
      session: { ...both.session, game: epicGame.name, phrase: epicGame.phrase },
      revision: 2,
    });
    files[0] = file('epic', { name: 'WalkMode.log' });
    files[1] = file('own', { source: 'snowman', modified: 900 });
    await store.refresh();
    expect(store.game()).toBe('the Epic game');
    expect(store.selected()?.id).toBe('own');
  });

  it('keeps the numbers of lines when the beginning of a long log drops out', async () => {
    const files = [file('a')];
    const { backend, store } = setUp(files);
    const lines = Array.from({ length: 400 }, (_, i) => `line ${i}`);
    const read = (from: number, to: number) => {
      files[0] = file('a', { size: to });
      backend.on('read_log', () => ({
        text: lines.slice(from, to).join('\r\n'),
        isTruncated: from > 0,
      }));
      return store.refresh();
    };
    await read(0, 200);
    expect(store.firstLine()).toBe(0);
    await read(20, 220);
    expect(store.firstLine()).toBe(20);
    await read(50, 250);
    expect(store.firstLine()).toBe(50);
    // Nothing in common with what was read before: all lines count as new.
    await read(300, 400);
    expect(store.firstLine()).toBe(250);
    // The log was started anew.
    await read(0, 10);
    expect(store.firstLine()).toBe(0);
  });

  it('chooses another log when the chosen one is gone', async () => {
    const files = [file('a', { modified: 200 }), file('b')];
    const { store } = setUp(files);
    await store.refresh();
    files.shift();
    await store.refresh();
    expect(store.selected()?.id).toBe('b');
    expect(store.content()?.text).toBe('text of b');
  });
});
