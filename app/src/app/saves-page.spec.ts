import '@angular/compiler';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import sidebarHtml from './app-sidebar.component.html?raw';
import { AppSidebarComponent } from './app-sidebar.component';
import { AppStateStore } from './app-state.store';
import { routes } from './app.routes';
import { TestBridge, createStore, deferred, stubLocalStorage } from './backend.test-bridge';
import { createTestMod, createTestState, epicGame, steamGame } from './backend.test-data';
import {
  createTestCopy,
  createTestSaves,
  createTestStatus,
  epicSaves,
  localTime,
  steamSaves,
} from './backend.test-saves';
import type { AppState, GoingBack, SaveList } from './backend.types';
import { DIALOGS } from './dialog.bridge';
import { GoingBackPanelComponent } from './going-back-panel.component';
import panelSource from './going-back-panel.component.ts?raw';
import helpHtml from './help-page.component.html?raw';
import { PromptDialogService } from './prompt-dialog.service';
import { SaveAutoStartComponent } from './save-auto-start.component';
import autoStartSource from './save-auto-start.component.ts?raw';
import rowHtml from './save-copy-row.component.html?raw';
import { SavesPageComponent } from './saves-page.component';
import pageHtml from './saves-page.component.html?raw';
import { SavesStore } from './saves.store';
import { SettingsPageComponent } from './settings-page.component';
import settingsHtml from './settings-page.component.html?raw';

// There is no page to put the focus on.
vi.mock('./focus-rescue', () => ({
  rescueFocus: () => undefined,
  rescueFocusOnChange: () => undefined,
}));

const running = createTestState([], {
  session: {
    phase: 'running',
    modded: true,
    message: '',
    game: 'Steam',
    phrase: 'the Steam game',
  },
});
const older = createTestCopy('older');
const working: GoingBack = {
  phase: 'working',
  copyId: 'older',
  slot: 2,
  madeAt: older.madeAt,
  map: '',
  message: '',
  canCancel: false,
};
const newest = createTestCopy('newest', { madeAt: localTime(28, 16, 47), isInFolder: true });

/** Creates the classes of components. Without a DOM, their templates are checked as text. */
async function setUp(
  list: SaveList = createTestSaves([newest, older]),
  state: AppState = createTestState(),
) {
  const backend = new TestBridge()
    .on('get_state', () => state)
    .on('list_saves', () => list)
    .on('saves_status', () => createTestStatus(1))
    .on('go_back_to_save', () => createTestStatus(2))
    .on('give_up_going_back', () => null)
    .on('copy_last_save', () => 'newest')
    .on('name_save_copy', () => null)
    .on('delete_save_copy', () => null);
  const app = createStore(AppStateStore, backend).store;
  await app.load();
  const { store: saves } = createStore(SavesStore, backend, [
    { provide: AppStateStore, useValue: app },
  ]);
  const prompts = new PromptDialogService();
  const providers = [
    { provide: AppStateStore, useValue: app },
    { provide: SavesStore, useValue: saves },
    { provide: PromptDialogService, useValue: prompts },
    { provide: DIALOGS, useValue: {} },
  ];
  await saves.start();
  await saves.open();
  const page = createStore(SavesPageComponent, backend, providers).store;
  return { app, backend, page, prompts, providers, saves };
}

/** Lets a handler get as far as its question. */
const settle = () => new Promise((resolve) => setTimeout(resolve));

beforeEach(() => {
  stubLocalStorage();
  vi.useFakeTimers({ toFake: ['Date'], now: localTime(28, 16, 50) * 1000 });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('the Saves page', () => {
  it('has a place of its own between Profiles and Settings', async () => {
    const { backend, providers } = await setUp();
    const sidebar = createStore(AppSidebarComponent, backend, providers).store;
    expect(sidebar['navigation'].map((item) => item.label)).toEqual([
      'Installed',
      'Online',
      'Profiles',
      'Saves',
      'Settings',
      'Logs',
      'Help',
    ]);
    expect(routes.some((route) => route.path === 'saves')).toBe(true);
  });

  it('asks when it opens and stops when it closes', async () => {
    const { page, saves } = await setUp();
    const open = vi.spyOn(saves, 'open');
    const close = vi.spyOn(saves, 'close');
    page.ngOnInit();
    expect(open).toHaveBeenCalledOnce();
    page.ngOnDestroy();
    expect(close).toHaveBeenCalledOnce();
  });

  it('opens the slot played last and stays there while the game saves', async () => {
    const list = createTestSaves([newest, createTestCopy('one', { slot: 1 })]);
    const { backend, page, saves } = await setUp(list);
    expect(page['slot']()?.slot).toBe(2);
    expect(page['copies']().map((copy) => copy.id)).toEqual(['newest']);
    backend.on('list_saves', () => ({ ...list, lastSlot: 1 }));
    await saves.refresh();
    expect(page['slot']()?.slot).toBe(2);
    page['selectSlot'](1);
    await saves.refresh();
    expect(page['copies']().map((copy) => copy.id)).toEqual(['one']);
  });

  it('moves to the last slot of another game, and off a slot that is gone', async () => {
    const { backend, page, saves } = await setUp();
    page['selectSlot'](1);
    backend.on('list_saves', () =>
      createTestSaves([], { folders: [steamSaves, epicSaves], folderId: epicSaves.id }),
    );
    await saves.refresh();
    expect(page['slot']()?.slot).toBe(2);
    backend.on('list_saves', () =>
      createTestSaves([], {
        folderId: epicSaves.id,
        slots: [{ slot: 1, isInUse: true, difficulty: 'normal' }],
        lastSlot: 0,
      }),
    );
    await saves.refresh();
    expect(page['slot']()?.slot).toBe(1);
  });

  it('puts the selector back if another game cannot be shown', async () => {
    const { backend, page } = await setUp();
    backend.on('list_saves', () => Promise.reject('No.'));
    const select = { value: epicSaves.id } as HTMLSelectElement;
    await page['selectFolder'](select);
    expect(select.value).toBe(steamSaves.id);
  });

  it('puts the selector back also if a second try fails that an event has caused', async () => {
    const { backend, page } = await setUp();
    const first = deferred<SaveList>();
    backend.on('list_saves', () => first.promise);
    const select = { value: epicSaves.id } as HTMLSelectElement;
    const selected = page['selectFolder'](select);
    backend.on('list_saves', () => Promise.reject('No.'));
    backend.emit('saves-changed', createTestStatus(5));
    first.resolve(createTestSaves([], { folderId: epicSaves.id }));
    await selected;
    expect(select.value).toBe(steamSaves.id);
  });

  it('names the game if there are several but only one has saves', async () => {
    const both = createTestState([], { installations: [steamGame, epicGame] });
    const { page, prompts } = await setUp(undefined, both);
    expect(page['onlyFolder']()?.name).toBe('Steam');
    expect(pageHtml).toContain('Saves of {{ folder.name }}');
    const asked = page['goBack'](older);
    await settle();
    expect(prompts.request()?.message).toContain('Slot 2 of the Steam game goes back');
    prompts.request()?.answer(null);
    await asked;
    expect((await setUp()).page['onlyFolder']()).toBeNull();
  });

  it('shows hundreds of saves in parts', async () => {
    const copies = Array.from({ length: 350 }, (_, i) =>
      createTestCopy(`c${i}`, { madeAt: localTime(28, 16, 0) - i * 60 }),
    );
    const { page } = await setUp(createTestSaves(copies));
    const shown = () => page['days']().flatMap((day) => day.entries).length;
    expect(shown()).toBe(100);
    expect(page['hiddenCount']()).toBe(250);
    page['showOlder']();
    expect(shown()).toBe(200);
    page['selectSlot'](1);
    expect(shown()).toBe(0);
    page['selectSlot'](2);
    expect(shown()).toBe(100);
  });

  it('goes back only after a yes', async () => {
    const { backend, page, prompts } = await setUp();
    const refused = page['goBack'](older);
    await settle();
    expect(prompts.request()?.title).toBe('Go back to 16:44?');
    expect(prompts.request()?.message).toContain('The last 3 minutes are undone.');
    prompts.request()?.answer(null);
    await refused;
    expect(backend.callsTo('go_back_to_save')).toEqual([]);

    const accepted = page['goBack'](older);
    await settle();
    prompts.request()?.answer('');
    await accepted;
    expect(backend.callsTo('go_back_to_save')).toEqual([{ id: 'older' }]);
  });

  it('asks with what is true now, not when the list was loaded', async () => {
    const { backend, page, prompts } = await setUp();
    backend.on('list_saves', () => createTestSaves([newest, older], { isRunning: true }));
    const asked = page['goBack'](older);
    await settle();
    expect(prompts.request()?.message).toContain('Quit the game now, in any way you like.');
    prompts.request()?.answer(null);
    await asked;
  });

  it('asks with the newest list if the game saves in between', async () => {
    const { backend, page, prompts } = await setUp();
    const [first, second] = [deferred<SaveList>(), deferred<SaveList>()];
    const answers = [first, second];
    backend.on('list_saves', () => answers.shift()?.promise);
    const asked = page['goBack'](older);
    backend.emit('saves-changed', createTestStatus(5));
    first.resolve(createTestSaves([newest, older]));
    await settle();
    expect(prompts.request()).toBeNull();
    second.resolve(createTestSaves([newest, older], { isRunning: true }));
    await settle();
    expect(prompts.request()?.message).toContain('Quit the game now');
    prompts.request()?.answer(null);
    await asked;
  });

  it('does not ask with an old list if no new one can be had', async () => {
    const { backend, page, prompts } = await setUp();
    backend.on('list_saves', () => Promise.reject('No.'));
    await page['goBack'](older);
    expect(prompts.request()).toBeNull();
  });

  it('does not ask while SnowMan is going back already, and says why', async () => {
    const { backend, page, prompts } = await setUp();
    expect(page['blockedReason']()).toBe('');
    backend.emit('saves-changed', createTestStatus(5, { goingBack: working }));
    expect(page['blockedReason']()).toContain('Slot 2');
    await page['goBack'](older);
    expect(prompts.request()).toBeNull();
    expect(pageHtml).toContain('id="saves-blocked"');
    expect(rowHtml).toContain('aria-describedby');
  });

  it('names, unnames and deletes', async () => {
    const { backend, page, prompts } = await setUp();
    const named = page['nameCopy'](older);
    prompts.request()?.answer('Before the bridge');
    await named;
    await page['removeName'](older);
    expect(backend.callsTo('name_save_copy')).toEqual([
      { id: 'older', name: 'Before the bridge' },
      { id: 'older', name: '' },
    ]);
    const deleted = page['deleteCopy'](older);
    expect(prompts.request()?.isDangerous).toBe(true);
    prompts.request()?.answer('');
    await deleted;
    expect(backend.callsTo('delete_save_copy')).toEqual([{ id: 'older' }]);
  });

  it('keeps the last save of the slot that is shown', async () => {
    const { backend, page, prompts } = await setUp();
    const kept = page['keepLast']();
    await settle();
    expect(backend.callsTo('copy_last_save')).toEqual([{ folderId: 'steam-7', slot: 2 }]);
    expect(prompts.request()?.title).toContain('slot 2');
    expect(prompts.request()?.input?.value).toMatch(/^Black River, .*16:47$/);
    prompts.request()?.answer('Mine');
    await kept;
    expect(backend.callsTo('name_save_copy')).toEqual([{ id: 'newest', name: 'Mine' }]);
  });

  it('names the save that it copied, not one that the game makes later', async () => {
    const { backend, page, prompts, saves } = await setUp();
    const copied = { ...newest, id: 'copied', madeAt: localTime(28, 16, 48) };
    backend
      .on('copy_last_save', () => 'copied')
      .on('list_saves', () => createTestSaves([copied, { ...newest, isInFolder: false }]));
    const kept = page['keepLast']();
    await settle();
    expect(prompts.request()?.input?.value).toMatch(/16:48$/);
    // Another game can be shown too by the time the player answers.
    backend.on('list_saves', () => createTestSaves([], { folderId: epicSaves.id }));
    await saves.refresh();
    prompts.request()?.answer('Mine');
    await kept;
    expect(backend.callsTo('name_save_copy')).toEqual([{ id: 'copied', name: 'Mine' }]);
  });

  it('suggests the name that the last save has already', async () => {
    const { page, prompts } = await setUp(createTestSaves([{ ...newest, name: 'Bridge' }]));
    void page['keepLast']();
    await settle();
    expect(prompts.request()?.input?.value).toBe('Bridge');
  });

  it('names nothing if the player backs out or the save cannot be copied', async () => {
    const { backend, page, prompts } = await setUp();
    const kept = page['keepLast']();
    await settle();
    prompts.request()?.answer(null);
    await kept;
    backend.on('copy_last_save', () => Promise.reject('No.'));
    await page['keepLast']();
    expect(prompts.request()).toBeNull();
    expect(backend.callsTo('name_save_copy')).toEqual([]);
  });

  it('shows that it waits until the game has saved', async () => {
    const { backend, page, prompts } = await setUp();
    const copied = deferred<string>();
    backend.on('copy_last_save', () => copied.promise);
    const kept = page['keepLast']();
    expect(page['isKeeping']()).toBe(true);
    expect(pageHtml).toMatch(
      /\[attr\.aria-disabled\]="isKeeping\(\)"[^>]*\(click\)="keepLast\(\)"/,
    );
    expect(pageHtml).toContain('Copying…');
    copied.resolve('newest');
    await settle();
    expect(page['isKeeping']()).toBe(false);
    prompts.request()?.answer(null);
    await kept;
  });

  it.each([
    ['another question is open', (page: SavesPageComponent) => void page['nameCopy'](older)],
    ['the page is closed', (page: SavesPageComponent) => page.ngOnDestroy()],
    [
      'another game is shown',
      (page: SavesPageComponent, backend: TestBridge) => {
        backend.on('list_saves', () => createTestSaves([], { folderId: epicSaves.id }));
        void page['selectFolder']({ value: epicSaves.id } as HTMLSelectElement);
      },
    ],
  ])('does not ask for a name late if %s', async (_, happen) => {
    const { backend, page, prompts } = await setUp();
    const notify = vi.spyOn(page['notifications'], 'info');
    const copied = deferred<string>();
    backend.on('copy_last_save', () => copied.promise);
    const kept = page['keepLast']();
    happen(page, backend);
    const open = prompts.request();
    copied.resolve('newest');
    await settle();
    expect(prompts.request()).toBe(open);
    expect(notify).toHaveBeenCalledWith(expect.stringContaining('slot 2'));
    open?.answer(null);
    await kept;
    expect(backend.callsTo('name_save_copy')).toEqual([]);
  });

  it('does not say why saves in between are missing, as it cannot know', () => {
    expect(rowHtml).toContain('Saves in between were not copied');
    expect(rowHtml).not.toContain('SnowMan was closed');
  });

  it('does not ask for a name while copying is off, unless the last save is stored', async () => {
    const { settings } = createTestState();
    const off = createTestState([], { settings: { ...settings, copySaves: false } });
    const missing = await setUp(createTestSaves([older]), off);
    await missing.page['keepLast']();
    expect(missing.backend.callsTo('copy_last_save')).toEqual([]);
    expect(missing.prompts.request()).toBeNull();
    const stored = await setUp(undefined, off);
    void stored.page['keepLast']();
    await settle();
    expect(stored.prompts.request()?.title).toContain('slot 2');
  });

  it('promises copies of the first save only while it copies', async () => {
    const { settings } = createTestState();
    expect((await setUp()).page['emptyText']()).toContain('as soon as the game makes one');
    const off = createTestState([], { settings: { ...settings, copySaves: false } });
    expect((await setUp(undefined, off)).page['emptyText']()).toContain('Switch copying on');
  });

  it('says whether it copies, and why that cannot be switched on now', async () => {
    const on = await setUp();
    expect(on.page['copyingText']()).toBe('Copying is on. Last copy: 16:47.');
    const none = await setUp(createTestSaves([]));
    expect(none.page['copyingText']()).toContain('no copies yet');

    const { settings } = createTestState();
    const off = createTestState([], { settings: { ...settings, copySaves: false } });
    const { backend, page } = await setUp(undefined, off);
    expect(page['copyingText']()).toContain('Copying is off');
    expect(page['copyingLock']()).toBe('');
    backend.on('update_settings', (args: { settings: object }) => ({ ...off, ...args }));
    await page['switchCopyingOn']();
    expect(page['isCopying']()).toBe(true);

    const locked = await setUp(undefined, { ...running, settings: off.settings });
    expect(locked.page['copyingLock']()).toContain('when the game session has ended');
  });
});

describe('going back in the sidebar', () => {
  it('is on every page, whether or not a session is open', () => {
    expect(sidebarHtml).toMatch(/^ {2}<app-going-back-panel /m);
  });

  it('offers to start the game only if that is possible', async () => {
    const during = await setUp(undefined, running);
    const panel = createStore(GoingBackPanelComponent, during.backend, during.providers).store;
    expect(panel['readiness']()?.canStartVanilla).toBe(false);
    const buttons = panelSource.slice(panelSource.indexOf('@if (notice.canStart)'));
    expect(buttons).toMatch(
      /!readiness\(\)\?\.canStartModded [^>]*\(click\)="app\.launch\(true\)"/,
    );
    expect(buttons).toMatch(
      /!readiness\(\)\?\.canStartVanilla [^>]*\(click\)="app\.launch\(false\)"/,
    );
    expect(panelSource.split('app.launch(')).toHaveLength(3);
  });

  it('can be cancelled and dismissed', () => {
    expect(panelSource).toMatch(/@if \(goingBack\.canCancel\)[^}]*saves\.cancelGoingBack\(\)/);
    expect(panelSource).toContain('(click)="saves.dismissNotice()"');
  });

  it('leaves a slot as it is only while that is repaired, and after a yes', async () => {
    const { backend, prompts, providers } = await setUp();
    const panel = createStore(GoingBackPanelComponent, backend, providers).store;
    expect(panelSource).toMatch(
      /@if \(goingBack\.phase === 'recovering'\)[^}]*\(click\)="giveUp\(goingBack\.slot\)"[^}]*Leave it as it is…/,
    );
    const recovering = createTestStatus(5, { goingBack: { ...working, phase: 'recovering' } });
    backend.emit('saves-changed', recovering);

    const refused = panel['giveUp'](2);
    expect(prompts.request()?.message).toContain('parts of two saves');
    prompts.request()?.answer(null);
    await refused;
    expect(backend.callsTo('give_up_going_back')).toHaveLength(0);

    const accepted = panel['giveUp'](2);
    prompts.request()?.answer('');
    await accepted;
    expect(backend.callsTo('give_up_going_back')).toHaveLength(1);

    // SnowMan finished the repair while the question was open.
    const late = panel['giveUp'](2);
    backend.emit('saves-changed', createTestStatus(6));
    prompts.request()?.answer('');
    await late;
    expect(backend.callsTo('give_up_going_back')).toHaveLength(1);
  });

  it('says that SnowMan has to run when the game starts', () => {
    expect(panelSource).toContain('Keep SnowMan open when you start the game.');
    expect(helpHtml).toContain('keep SnowMan open when you start the game');
  });

  it('blocks the start while saves are changed, but not while it waits for the game', async () => {
    const mod = createTestMod('a');
    const { backend, providers } = await setUp(undefined, createTestState([mod]));
    const sidebar = createStore(AppSidebarComponent, backend, providers).store;
    expect(sidebar['readiness']()?.canStartModded).toBe(true);
    const waiting = { ...working, phase: 'waitingForGame' } as const;
    backend.emit('saves-changed', createTestStatus(5, { goingBack: waiting }));
    expect(sidebar['readiness']()?.canStartModded).toBe(true);
    backend.emit('saves-changed', createTestStatus(6, { goingBack: working }));
    expect(sidebar['readiness']()).toMatchObject({
      canStartModded: false,
      canStartVanilla: false,
      message: 'SnowMan is going back to a save. Wait until that is done.',
    });
    // It can be about the saves of a game that is no longer in the list. The backend knows.
    const recovering = { ...working, phase: 'recovering' } as const;
    backend.emit('saves-changed', createTestStatus(7, { goingBack: recovering }));
    expect(sidebar['readiness']()?.canStartModded).toBe(true);
  });

  it('does not block a game that may be another one', async () => {
    const both = createTestState([], { installations: [steamGame, epicGame] });
    const { backend, providers } = await setUp(undefined, both);
    const sidebar = createStore(AppSidebarComponent, backend, providers).store;
    backend.emit('saves-changed', createTestStatus(5, { goingBack: working }));
    expect(sidebar['readiness']()?.canStartVanilla).toBe(true);
  });
});

describe('copying whenever the player plays', () => {
  it('copies the line for Steam', async () => {
    const { backend, providers } = await setUp();
    const writeText = vi.fn(async () => undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    const { store, notifications } = createStore(SaveAutoStartComponent, backend, providers);
    await store['copy']({ value: 'line' } as HTMLInputElement);
    expect(writeText).toHaveBeenCalledWith('line');
    expect(notifications.notifications()[0].kind).toBe('success');
  });

  it('leaves the switch as it was if Windows refuses', async () => {
    const { backend, providers } = await setUp();
    backend.on('start_with_windows', () => Promise.reject('No.'));
    const { store } = createStore(SaveAutoStartComponent, backend, providers);
    const checkbox = { checked: true } as HTMLInputElement;
    await store['toggleWindows'](checkbox);
    expect(checkbox.checked).toBe(false);
    expect(backend.callsTo('start_with_windows')).toEqual([{ enabled: true }]);
  });

  it('leaves the switch of a game as it was if that is refused', async () => {
    const { backend, providers } = await setUp();
    backend.on('start_with_game', () => Promise.reject('Close the game first.'));
    const { store } = createStore(SaveAutoStartComponent, backend, providers);
    const checkbox = { checked: true } as HTMLInputElement;
    await store['toggleGame']('epic', checkbox);
    expect(checkbox.checked).toBe(false);
    expect(backend.callsTo('start_with_game')).toEqual([
      { installationId: 'epic', isWanted: true },
    ]);
  });

  it('looks again when the games or the session change', async () => {
    const { backend, providers, saves } = await setUp();
    backend.on('auto_start', () => ({
      steamLaunchOption: '',
      isStartedWithWindows: false,
      epicStarters: [],
    }));
    backend.emit('state-changed', { ...running, revision: 10 });
    expect(backend.callsTo('auto_start')).toHaveLength(0);
    createStore(SaveAutoStartComponent, backend, providers).store.ngOnInit();
    await settle();
    expect(saves.autoStart()).not.toBeNull();
    backend.emit('state-changed', { ...createTestState(), revision: 11 });
    const both = createTestState([], { installations: [steamGame, epicGame], revision: 12 });
    backend.emit('state-changed', both);
    backend.emit('state-changed', { ...both, revision: 13 });
    expect(backend.callsTo('auto_start')).toHaveLength(3);
  });

  it('says what the switch for Epic does, and why it cannot be used', () => {
    const text = autoStartSource.replace(/\s+/g, ' ');
    expect(text).toContain('Start with the game from');
    expect(text).toContain('{{ starter.problem }}');
    for (const html of [text, helpHtml.replace(/\s+/g, ' ')]) {
      expect(html).toContain('version.dll');
      expect(html).toContain('Nothing runs while you do not play');
      expect(html).toContain('antivirus');
    }
  });

  it('is offered on the Saves page and in Settings', () => {
    expect(pageHtml).toContain('<app-save-auto-start');
    expect(settingsHtml).toContain('<app-save-auto-start');
  });
});

describe('Settings and Help', () => {
  it('switch the copies on and off', async () => {
    const { backend, providers } = await setUp();
    backend.on('update_settings', () => createTestState());
    const settings = createStore(SettingsPageComponent, backend, providers).store;
    settings['toggle']('copySaves', { checked: false } as HTMLInputElement);
    await settle();
    expect(backend.callsTo('update_settings')).toMatchObject([{ settings: { copySaves: false } }]);
    expect(settingsHtml).toContain('Keep copies of my saves');
  });

  it('explain how to go back', () => {
    expect(helpHtml).toContain('Going back to an earlier save');
    expect(helpHtml).toContain('close the window');
    expect(helpHtml).toContain('Leave it as it is');
  });

  it('do not promise that every save is kept for ever', () => {
    for (const html of [settingsHtml, helpHtml]) {
      expect(html.replace(/\s+/g, ' ')).toContain(
        'Of older saves only some are kept; a save that you name always stays.',
      );
    }
    expect(settingsHtml).not.toMatch(/go back to each of\s+them/);
  });
});
