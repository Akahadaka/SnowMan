import '@angular/compiler';
import { DOCUMENT, type StaticProvider, type Type } from '@angular/core';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppSidebarComponent } from './app-sidebar.component';
import sidebarHtml from './app-sidebar.component.html?raw';
import { AppStateStore } from './app-state.store';
import { AppComponent } from './app.component';
import { TestBridge, createStore, stubLocalStorage } from './backend.test-bridge';
import { createTestState, epicGame, otherGame, steamGame } from './backend.test-data';
import type { AppState, SessionPhase } from './backend.types';
import { DIALOGS } from './dialog.bridge';
import { GameFinderComponent } from './game-finder.component';
import finderSource from './game-finder.component.ts?raw';
import { HelpPageComponent } from './help-page.component';
import { describePhase } from './launch-readiness';
import { PromptDialogService } from './prompt-dialog.service';
import { SavesStore } from './saves.store';
import { SessionPanelComponent } from './session-panel.component';
import panelSource from './session-panel.component.ts?raw';
import { SettingsPageComponent } from './settings-page.component';
import settingsHtml from './settings-page.component.html?raw';

const both = createTestState([], { installations: [steamGame, epicGame], revision: 1 });
const onEpic = { ...both, activeInstallationId: epicGame.id, revision: 2 };

const dialogs = {
  pickFolder: vi.fn(async (): Promise<string | null> => 'E:\\Epic Games\\SnowRunner'),
};

/** Creates the classes of components. Without a DOM, their templates are checked as text. */
async function setUp(state: AppState) {
  const backend = new TestBridge().on('get_state', () => state);
  const { store, notifications } = createStore(AppStateStore, backend);
  await store.load();
  const prompts = new PromptDialogService();
  const providers: StaticProvider[] = [
    { provide: AppStateStore, useValue: store },
    { provide: PromptDialogService, useValue: prompts },
    { provide: DOCUMENT, useValue: {} },
    { provide: DIALOGS, useValue: dialogs },
  ];
  const { store: saves } = createStore(SavesStore, backend, providers);
  providers.push({ provide: SavesStore, useValue: saves });
  const create = <T>(type: Type<T>) => {
    const component = createStore(type, backend, providers);
    return { component: component.store, notifications: component.notifications };
  };
  return { backend, store, prompts, notifications, create };
}

beforeEach(() => void stubLocalStorage());
afterEach(() => void vi.unstubAllGlobals());

describe('the switch in the sidebar', () => {
  const select = (value: string) => ({ value }) as HTMLSelectElement;

  it('shows a name for one installation and a selector for several', async () => {
    const onlyGame = async (state: AppState) =>
      (await setUp(state)).create(AppSidebarComponent).component['onlyGame']();
    expect(await onlyGame(createTestState())).toEqual(steamGame);
    expect(await onlyGame(both)).toBeNull();
    // A single one that is not in use has to stay selectable.
    expect(await onlyGame(createTestState([], { activeInstallationId: '' }))).toBeNull();
  });

  it('writes the name of the only game in the sidebar', () => {
    const start = sidebarHtml.indexOf('@if (onlyGame(); as game) {');
    const end = sidebarHtml.indexOf('} @else if (store.installations().length) {');
    expect(start).toBeGreaterThan(0);
    const only = sidebarHtml.slice(start, end);
    expect(only).toMatch(/Game:\s*<\/span>\s*{{ describeInstallation\(game\) }}/);
  });

  it('switches', async () => {
    const { backend, store, create } = await setUp(both);
    backend.on('select_installation', () => onEpic);
    const picked = select(epicGame.id);
    await create(AppSidebarComponent).component['selectGame'](picked);
    expect(backend.callsTo('select_installation')).toEqual([{ id: epicGame.id }]);
    expect(store.activeInstallation()).toEqual(epicGame);
    expect(picked.value).toBe(epicGame.id);
  });

  it('goes back to the active game if the switch is refused', async () => {
    const { backend, notifications, create } = await setUp(both);
    const before = notifications.notifications().length;
    backend.on('select_installation', () => Promise.reject('Wait until the game has closed.'));
    const picked = select(epicGame.id);
    await create(AppSidebarComponent).component['selectGame'](picked);
    expect(picked.value).toBe(steamGame.id);
    expect(notifications.notifications()).toHaveLength(before + 1);
  });

  it('is a native select with a label, a reason, and no choice of a missing game', () => {
    const start = sidebarHtml.indexOf('for="active-game"');
    const end = sidebarHtml.indexOf('for="active-profile"');
    expect(start).toBeGreaterThan(0);
    expect(start).toBeLessThan(end);
    const control = sidebarHtml.slice(start, end);
    expect(control).toMatch(/<select[^>]+id="active-game"/);
    expect(control).toMatch(/<select\s+#gameSelect[^>]+\(change\)="selectGame\(gameSelect\)"/);
    expect(control).toContain('[disabled]="!!store.switchLock()"');
    expect(control).toContain(`[attr.aria-describedby]="store.switchLock() ? 'game-lock' : null"`);
    expect(control).toContain('id="game-lock"');
    expect(control).toContain('[disabled]="!game.isFound"');
  });
});

describe('a long folder name', () => {
  // Without this column, a grid grows with its longest word, out of the sidebar.
  it('widens neither the session panel nor the Start buttons', () => {
    expect(panelSource).toMatch(/<section\s+class="grid grid-cols-\[minmax\(0,1fr\)\] /);
    expect(panelSource).toMatch(/class="[^"]*break-words[^"]*">{{ title\(\) }}/);
    expect(panelSource).toMatch(/class="[^"]*break-words[^"]*">{{ message\(\) }}/);
    expect(sidebarHtml).toMatch(
      /readiness\(\); as readiness\) {\s*<div class="grid grid-cols-\[minmax\(0,1fr\)\] /,
    );
  });
});

describe('questions about game files', () => {
  /** A session of the Steam game, while the list says that Epic is active. */
  const steamSession = (phase: SessionPhase, message = '') =>
    createTestState([], {
      installations: [steamGame, epicGame],
      activeInstallationId: epicGame.id,
      session: { phase, modded: true, message, game: 'Steam', phrase: 'the Steam game' },
    });

  it.each([
    [SessionPanelComponent, 'restore'],
    [HelpPageComponent, 'restore'],
    [AppSidebarComponent, 'forgetSession'],
  ])('name the game of the session, not the active one (%o)', async (type, method) => {
    const { create, prompts } = await setUp(steamSession('running'));
    const { component } = create<object>(type);
    const asked = (component as Record<string, () => Promise<void>>)[method]();
    expect(prompts.request()?.title).toContain('the Steam game');
    expect(prompts.request()?.message).toContain('the Steam game');
    prompts.request()?.answer(null);
    await asked;
  });

  it('do not ask for the game when only the Mods folder is left', async () => {
    const left = {
      ...steamSession('idle'),
      needsRestore: true,
      onlyModsFolderLeft: true,
    };
    const { create, prompts } = await setUp(left);
    for (const [type, method] of [
      [HelpPageComponent, 'restore'],
      [AppSidebarComponent, 'forgetSession'],
    ] as const) {
      const component = create<object>(type).component as Record<string, () => Promise<void>>;
      const asked = component[method]();
      const { title, message } = prompts.request() ?? { title: '', message: '' };
      expect(title).toContain('the Mods folder');
      expect(title + message).not.toContain('the files of the Steam game');
      expect(message).not.toContain('verify');
      prompts.request()?.answer(null);
      await asked;
    }
    expect(describePhase({ ...left, session: { ...left.session, phase: 'restoring' } })).toBe(
      'Restoring the Mods folder',
    );
  });

  it('says in the session panel which game has the mods', async () => {
    const { create } = await setUp(steamSession('running'));
    const panel = create(SessionPanelComponent).component;
    expect(panel['title']()).toBe('The Steam game is running');
    expect(panel['message']()).toContain('Mods are active in the Steam game.');
    expect(panel['canRestore']()).toBe(true);
  });

  it('still says which game has the mods while both run', async () => {
    const note = 'The Epic game is running too.';
    const { create } = await setUp(steamSession('running', note));
    const message = create(SessionPanelComponent).component['message']();
    expect(message).toContain('Mods are active in the Steam game.');
    expect(message).toContain(note);
  });

  it('shows the message of the backend while waiting, without Restore now', async () => {
    const message = 'The Steam game is back to normal.';
    const { create } = await setUp(steamSession('waiting', message));
    const panel = create(SessionPanelComponent).component;
    expect(panel['title']()).toBe('Waiting for the other game');
    expect(panel['message']()).toBe(message);
    expect(panel['canRestore']()).toBe(false);
    expect(create(HelpPageComponent).component['canRestore']()).toBe(false);
  });

  it('does not call a restore finished while the Mods folder still waits', async () => {
    const { backend, create, prompts } = await setUp(steamSession('running'));
    backend.on('restore_game', () => steamSession('waiting'));
    const { component, notifications } = create(HelpPageComponent);
    const restored = component['restore']();
    prompts.request()?.answer('');
    await restored;
    expect(backend.callsTo('restore_game')).toHaveLength(1);
    expect(notifications.notifications()).toEqual([]);
  });
});

describe('the list of installations', () => {
  const place = () => ({ focus: vi.fn() }) as unknown as HTMLElement;

  it('uses one, and keeps the keyboard in its row', async () => {
    const { backend, create } = await setUp(both);
    backend.on('select_installation', () => onEpic);
    const row = place();
    await create(GameFinderComponent).component['use'](epicGame, row);
    expect(backend.callsTo('select_installation')).toEqual([{ id: epicGame.id }]);
    expect(row.focus).toHaveBeenCalled();
  });

  it('adds a folder with the store that its path suggests', async () => {
    const { backend, create } = await setUp(createTestState());
    backend.on('add_installation', () => onEpic);
    await create(GameFinderComponent).component['addFolder']();
    expect(backend.callsTo('add_installation')).toEqual([
      { installPath: 'E:\\Epic Games\\SnowRunner', store: 'epic' },
    ]);
  });

  it('removes one', async () => {
    const { backend, store, create } = await setUp(both);
    backend.on('remove_installation', () => ({ ...createTestState(), revision: 2 }));
    await create(GameFinderComponent).component['remove'](epicGame, place());
    expect(backend.callsTo('remove_installation')).toEqual([{ id: epicGame.id }]);
    expect(store.installations()).toEqual([steamGame]);
  });

  it('follows a game that was moved', async () => {
    const { backend, create, notifications } = await setUp(both);
    const before = notifications.notifications().length;
    const finder = create(GameFinderComponent).component;
    backend.on('change_installation_folder', () => both);
    await finder['changeFolder'](otherGame);
    expect(dialogs.pickFolder).toHaveBeenCalledWith(expect.any(String), 'D:\\Copy');
    expect(backend.callsTo('change_installation_folder')).toEqual([
      { id: otherGame.id, installPath: 'E:\\Epic Games\\SnowRunner' },
    ]);
    dialogs.pickFolder.mockResolvedValueOnce(null);
    await finder['changeFolder'](otherGame);
    expect(backend.callsTo('change_installation_folder')).toHaveLength(1);
    expect(notifications.notifications()).toHaveLength(before);
  });

  it('says when a search finds nothing new', async () => {
    const { backend, create } = await setUp(createTestState());
    const finder = create(GameFinderComponent).component;
    backend.on('detect_games', () => createTestState());
    await finder['search']();
    expect(finder['note']()).toBe('Nothing new was found.');
    backend.on('detect_games', () => both);
    await finder['search']();
    expect(finder['note']()).toBe('');
  });

  it('offers only what is possible', () => {
    expect(finderSource).toMatch(
      /@if \(!game\.isDetected \|\| !game\.isFound\) {\s*<button[^@]+Change folder…\s*<\/button>\s*<button[^@]+Remove\s*<\/button>/,
    );
    expect(finderSource).toMatch(
      /<button[^@]+\(click\)="changeFolder\(game\)"\s*>\s*Change folder…\s*<\/button>/,
    );
    expect(finderSource).toContain('[disabled]="!game.isFound || isBlocked()"');
    for (const text of ['In use', 'Use this', 'Not found', 'Search again', 'Add a folder…']) {
      expect(finderSource).toContain(text);
    }
  });
});

describe('the first page', () => {
  const unchosen = { ...both, activeInstallationId: '', gameReady: false };

  it('stays until the chosen game works', async () => {
    const { backend, create } = await setUp(unchosen);
    const app = create(AppComponent).component;
    expect(app['needsSetup']()).toBe(true);
    backend.emit('state-changed', { ...both, gameReady: false, revision: 2 });
    expect(app['needsSetup'](), 'the page says what is wrong').toBe(true);
    backend.emit('state-changed', { ...both, revision: 3 });
    expect(app['needsSetup']()).toBe(false);
    backend.emit('state-changed', { ...both, gameReady: false, revision: 4 });
    expect(app['needsSetup'](), 'later problems belong in the settings').toBe(false);
  });

  it('can be skipped, and does not return with the next change', async () => {
    const { backend, create } = await setUp(unchosen);
    const app = create(AppComponent).component;
    app['needsSetup']();
    app['needsSetup'].set(false);
    backend.emit('state-changed', { ...unchosen, revision: 2 });
    expect(app['needsSetup']()).toBe(false);
  });
});

describe('the settings', () => {
  const page = async (state: AppState) => {
    const { create, ...rest } = await setUp(state);
    return { ...rest, settings: create(SettingsPageComponent).component };
  };

  it('let the player correct the store only of a folder that SnowMan did not find', async () => {
    const added = [{ ...steamGame, isDetected: false }];
    const found = await page(createTestState());
    expect(found.settings['canChooseStore']()).toBe(false);
    const byHand = await page(createTestState([], { installations: added }));
    expect(byHand.settings['canChooseStore']()).toBe(true);
    const none = await page(createTestState([], { activeInstallationId: '' }));
    expect(none.settings['canChooseStore']()).toBe(false);
  });

  it('only save the store, without looking for a game', async () => {
    const { backend, settings } = await page(createTestState());
    backend.on('update_settings', () => createTestState());
    await settings['setStore']({ value: 'epic' } as HTMLSelectElement);
    expect(backend.callsTo('update_settings')).toEqual([
      { settings: { ...createTestState().settings, store: 'epic' } },
    ]);
    expect(backend.callsTo('detect_games')).toEqual([]);

    backend.on('update_settings', () => Promise.reject('No'));
    const refused = { value: 'other' } as HTMLSelectElement;
    await settings['setStore'](refused);
    expect(refused.value).toBe('steam');
  });

  it('do not offer the store of a copy that has none', async () => {
    const asked = await page(createTestState());
    expect(asked.settings['hasStore']()).toBe(true);
    const state = createTestState();
    const copy = await page({ ...state, settings: { ...state.settings, store: 'other' } });
    expect(copy.settings['hasStore']()).toBe(false);
    const modes = settingsHtml.slice(settingsHtml.indexOf('settings-launch'));
    expect(modes).toMatch(/@if \(hasStore\(\)\) {\s*<fieldset/);
    expect(modes).toMatch(/} @else {\s*<p[^>]*>\s*SnowMan starts\s/);
  });

  it('show the list, and the files of the active game below it', () => {
    expect(settingsHtml).toContain('<app-game-finder');
    expect(settingsHtml).not.toContain('label="Game folder"');
  });
});
