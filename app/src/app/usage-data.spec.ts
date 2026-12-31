import '@angular/compiler';
import { Router } from '@angular/router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import shellSource from './app-shell.component.ts?raw';
import { AppStateStore } from './app-state.store';
import { createFakeBridges } from './backend.fake';
import { TestBridge, createStore, deferred, stubLocalStorage } from './backend.test-bridge';
import { createTestState } from './backend.test-data';
import type { AppState, UsageData } from './backend.types';
import { moveFocus } from './focus-rescue';
import listSource from './notification-list.component.ts?raw';
import { reportOnScreen } from './on-screen';
import settingsHtml from './settings-page.component.html?raw';
import { UsageDataPanelComponent } from './usage-data-panel.component';
import panelHtml from './usage-data-panel.component.html?raw';
import { UsageNoticeComponent } from './usage-notice.component';
import noticeSource from './usage-notice.component.ts?raw';

// There is no page to render or to put the focus on.
vi.mock('./focus-rescue', () => ({ rescueFocus: vi.fn(), moveFocus: vi.fn() }));
vi.mock('./on-screen', () => ({ reportOnScreen: vi.fn() }));

const ID = '1234567890.987654321';
/** The run that shows the notice first. */
const due: UsageData = { isOn: true, isSending: false, isNoticeDue: true, id: '', formerId: '' };
/** A later run. */
const withId: UsageData = { ...due, isSending: true, id: ID };
const off: UsageData = { ...due, isOn: false, isNoticeDue: false };
const withUsage = (usage: UsageData | null, revision = 0): AppState =>
  createTestState([], { usage, revision });
const oneLine = (text: string) => text.replace(/\s+/g, ' ');

async function setUp(usage: UsageData | null) {
  const backend = new TestBridge()
    .on('get_state', () => withUsage(usage))
    .on('usage_notice_shown', () => null)
    .on('open_url', () => null);
  const { store: app, notifications } = createStore(AppStateStore, backend);
  await app.load();
  const navigateByUrl = vi.fn(async () => true);
  const providers = [
    { provide: AppStateStore, useValue: app },
    { provide: Router, useValue: { navigateByUrl } },
  ];
  const messages = () => notifications.notifications().map((entry) => entry.message);
  return { app, backend, messages, navigateByUrl, providers };
}

beforeEach(() => {
  stubLocalStorage();
  vi.clearAllMocks();
});
afterEach(() => vi.unstubAllGlobals());

describe('the store', () => {
  it('saves the choice without waiting for a search for the game', async () => {
    const { app, backend } = await setUp(due);
    backend.on('detect_games', () => new Promise(() => undefined));
    backend.on('set_usage_data', () => withUsage(off, 1));
    void app.detectGames();
    expect(await app.setUsageData(false)).toBe(true);
    expect(backend.callsTo('set_usage_data')).toEqual([{ enabled: false }]);
    expect(app.state()?.usage).toEqual(off);
  });

  it('shows what is true after the choice could not be saved, and says so', async () => {
    const { app, backend, messages } = await setUp(withId);
    const now = { ...off, formerId: ID };
    backend.on('get_state', () => withUsage(now, 1));
    backend.on('set_usage_data', () => Promise.reject('It is off until you close SnowMan.'));
    expect(await app.setUsageData(false)).toBe(false);
    expect(app.state()?.usage).toEqual(now);
    expect(messages()).toEqual(['It is off until you close SnowMan.']);
  });

  it('stays as it was after a failed Keep on', async () => {
    const { app, backend, messages } = await setUp(withId);
    backend.on('set_usage_data', () => Promise.reject('Nothing has changed.'));
    expect(await app.setUsageData(true)).toBe(false);
    expect(app.state()?.usage).toEqual(withId);
    expect(messages()).toEqual(['Nothing has changed.']);
  });

  it('does not trouble the player if the notice cannot be noted as seen', async () => {
    const { app, backend, messages } = await setUp(due);
    backend.on('usage_notice_shown', () => Promise.reject('The disk is full.'));
    await app.reportUsageNotice();
    expect(messages()).toEqual([]);
  });

  it('opens the privacy page', async () => {
    const { app, backend } = await setUp(due);
    await app.openPrivacyPage();
    expect(backend.callsTo('open_url')).toEqual([
      { url: 'https://snowrunner-mod-manager.web.app/privacy/' },
    ]);
  });
});

describe('the notice', () => {
  const create = async (usage: UsageData | null) => {
    const all = await setUp(usage);
    const notice = createStore(UsageNoticeComponent, all.backend, all.providers).store;
    return { ...all, notice };
  };

  it('shows only while it is due', async () => {
    expect((await create(due)).notice['isDue']()).toBe(true);
    expect((await create(withId)).notice['isDue']()).toBe(true);
    expect((await create(off)).notice['isDue']()).toBe(false);
    expect((await create({ ...withId, isNoticeDue: false })).notice['isDue']()).toBe(false);
    expect((await create(null)).notice['isDue']()).toBe(false);
  });

  it('is noted as seen by what watches the screen, not before', async () => {
    const { backend } = await create(due);
    expect(backend.callsTo('usage_notice_shown')).toEqual([]);
    const [isShown, action] = vi.mocked(reportOnScreen).mock.calls[0];
    expect(isShown()).toBe(true);
    action();
    expect(backend.callsTo('usage_notice_shown')).toHaveLength(1);
  });

  it.each([off, { ...withId, isNoticeDue: false }, null])(
    'is not noted while it is not there (%o)',
    async (usage) => {
      await create(usage);
      const [isShown] = vi.mocked(reportOnScreen).mock.calls[0];
      expect(isShown()).toBe(false);
    },
  );

  it('is announced once it can be seen, until it is answered', async () => {
    const { backend, notice } = await create(due);
    expect(notice['announcement']()).toBe('');
    const [isShown, action] = vi.mocked(reportOnScreen).mock.calls[0];
    action();
    expect(notice['announcement']()).toContain('Usage data is on');
    backend.on('set_usage_data', () => withUsage(off, 1));
    await notice['answer'](false);
    expect(notice['announcement']()).toBe('');
    expect(isShown()).toBe(false);
  });

  it('has the place of the announcement on the page before there is one', () => {
    const place = noticeSource.search(/<p[^>]*role="status"[^>]*>{{ announcement\(\) }}/);
    expect(place).toBeGreaterThan(-1);
    expect(place).toBeLessThan(noticeSource.indexOf('@if (isDue'));
  });

  it('stays after a Keep on that could not be saved', async () => {
    const { backend, navigateByUrl, notice } = await create(withId);
    backend.on('set_usage_data', () => Promise.reject('Nothing has changed.'));
    await notice['answer'](true);
    expect(notice['isDue']()).toBe(true);
    expect(navigateByUrl).not.toHaveBeenCalled();
  });

  it('is not covered by messages, which stay above it', () => {
    expect(noticeSource).toContain('[anchor-name:--usage-notice]');
    expect(listSource).toContain('anchor(--usage-notice top, 0px)');
  });

  it('keeps it on', async () => {
    const { backend, navigateByUrl, notice } = await create(withId);
    backend.on('set_usage_data', () => withUsage({ ...withId, isNoticeDue: false }, 1));
    await notice['answer'](true);
    expect(backend.callsTo('set_usage_data')).toEqual([{ enabled: true }]);
    expect(navigateByUrl).not.toHaveBeenCalled();
    expect(notice['isDue']()).toBe(false);
  });

  it('just closes when it is turned off before anything was sent', async () => {
    const { backend, navigateByUrl, notice } = await create(due);
    backend.on('set_usage_data', () => withUsage(off, 1));
    await notice['answer'](false);
    expect(backend.callsTo('set_usage_data')).toEqual([{ enabled: false }]);
    expect(navigateByUrl).not.toHaveBeenCalled();
  });

  it.each([true, false])('leads to the old id (choice saved: %s)', async (isSaved) => {
    const now = withUsage({ ...off, formerId: ID }, 1);
    const { backend, navigateByUrl, notice } = await create(withId);
    backend.on('set_usage_data', () => (isSaved ? now : Promise.reject('Not saved.')));
    backend.on('get_state', () => now);
    await notice['answer'](false);
    expect(navigateByUrl).toHaveBeenCalledWith('/settings');
    expect(moveFocus).toHaveBeenCalledTimes(1);
  });

  it('takes one answer at a time', async () => {
    const { backend, notice } = await create(due);
    const answer = deferred<AppState>();
    backend.on('set_usage_data', () => answer.promise);
    const first = notice['answer'](false);
    await notice['answer'](true);
    answer.resolve(withUsage(off, 1));
    await first;
    expect(backend.callsTo('set_usage_data')).toEqual([{ enabled: false }]);
  });

  it('is a labelled region with two equal buttons, and not a dialog', () => {
    expect(noticeSource).toMatch(/<section[^>]*aria-labelledby="usage-notice-title"/);
    expect(noticeSource).not.toMatch(/<dialog|autofocus|aria-modal/);
    const buttons = [...noticeSource.matchAll(/<button[^>]*class="(btn[^"]*)"[^>]*>\s*([^<]*)</g)];
    expect(buttons.map((match) => match[2].trim())).toEqual(['Turn off', 'Keep on']);
    expect(buttons[0][1]).toBe(buttons[1][1]);
    expect(shellSource).toContain('<app-usage-notice');
  });

  it('says in the first run that nothing is sent yet, and later that it is', async () => {
    const first = (await create(due)).notice['timing']();
    expect(first).toContain('Nothing is sent now');
    expect(first).toContain('next start');
    expect(first).toContain('unless you turn it off');

    const later = (await create(withId)).notice['timing']();
    expect(later).toContain('SnowMan sends it now');
    expect(later).toContain('Turn it off to stop');
    expect(later).not.toMatch(/next start|nothing is sent/i);

    // The id is made a little after sending has begun, so it does not decide.
    expect((await create({ ...withId, id: '' })).notice['timing']()).toBe(later);
  });

  it('says in every run that doing nothing means on, and who gets what', () => {
    const text = oneLine(noticeSource);
    expect(text).toContain('Usage data is on</h2>');
    expect(text).toContain('{{ timing() }} If you do nothing, it stays on');
    for (const part of ['Google Analytics', 'random id', 'country', 'Steam or Epic']) {
      expect(text).toContain(part);
    }
  });
});

describe('Usage data in Settings', () => {
  const create = async (usage: UsageData | null) => {
    const all = await setUp(usage);
    const panel = createStore(UsageDataPanelComponent, all.backend, all.providers).store;
    return { ...all, panel };
  };

  it('is there only if this SnowMan can send, and is never locked', () => {
    expect(oneLine(settingsHtml)).toMatch(
      /@if \(store\.state\(\)\?\.usage\) { <section id="usage-data" tabindex="-1"/,
    );
    expect(settingsHtml).toContain('<app-usage-data-panel');
    expect(panelHtml).not.toMatch(/lockReason|isLocked|\[disabled\]/);
  });

  it('asks for the state when it opens, because the id is made without an event', async () => {
    const { app, backend, panel } = await create({ ...withId, id: '' });
    backend.on('get_state', () => withUsage(withId));
    panel.ngOnInit();
    await vi.waitFor(() => expect(app.state()?.usage?.id).toBe(ID));
  });

  it('says that there is no id only in a run that makes none', () => {
    const [sending, waiting] = oneLine(panelHtml)
      .split('@if (usage.isSending) {')[1]
      .split('} @else {');
    expect(sending).not.toMatch(/no id/i);
    expect(sending).toContain('when you open Settings');
    expect(waiting).toContain('There is no id until then');
  });

  it('follows the state after a click, whatever became of it', async () => {
    const { backend, panel } = await create(withId);
    backend.on('set_usage_data', () => Promise.reject('Not saved.'));
    const checkbox = { checked: false } as HTMLInputElement;
    await panel['toggle'](checkbox);
    expect(backend.callsTo('set_usage_data')).toEqual([{ enabled: false }]);
    expect(checkbox.checked).toBe(true);
  });

  it('copies the id', async () => {
    const { panel } = await create(withId);
    const writeText = vi.fn();
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    await panel['copy']({ value: ID } as HTMLInputElement);
    expect(writeText).toHaveBeenCalledWith(ID);
  });

  it('says where to send the id, and where not', () => {
    const text = oneLine(panelHtml);
    expect(text).toContain('email address on the privacy page');
    expect(text).toContain('not put it in a GitHub issue');
    expect(text).toContain('IP address');
  });
});

it('no text uses words that promise too much', () => {
  expect(noticeSource + panelHtml).not.toMatch(/anonym|consent/i);
});

describe('the pretend backend', () => {
  const start = async (scenario: string) => {
    const { backend } = createFakeBridges(scenario);
    return { backend, usage: (await backend.invokeCommand('get_state')).usage };
  };

  it('has no usage data unless it is asked for', async () => {
    expect((await start('')).usage).toBeNull();
    expect((await start('notice')).usage).toEqual(due);
    expect((await start('unanswered')).usage).toEqual(withId);
  });

  it('keeps the old id until it is switched on again', async () => {
    const { backend } = await start('unanswered');
    const set = async (enabled: boolean) =>
      (await backend.invokeCommand('set_usage_data', { enabled })).usage;
    expect(await set(false)).toEqual({ ...off, formerId: ID });
    expect(await set(true)).toEqual({ ...withId, isNoticeDue: false, id: '' });
  });

  it('sends nothing in the run that shows the notice first, whatever the answer', async () => {
    const { backend } = await start('notice');
    const { usage } = await backend.invokeCommand('set_usage_data', { enabled: true });
    expect(usage).toEqual({ ...due, isNoticeDue: false });
  });

  it('can fail to save, and is off all the same', async () => {
    const { backend } = await start('unsaved');
    await expect(backend.invokeCommand('set_usage_data', { enabled: false })).rejects.toContain(
      'only until SnowMan is closed',
    );
    expect((await backend.invokeCommand('get_state')).usage).toEqual({ ...off, formerId: ID });
  });

  it('can fail to keep it on, and changes nothing', async () => {
    const { backend } = await start('unsaved');
    await expect(backend.invokeCommand('set_usage_data', { enabled: true })).rejects.toContain(
      'nothing has changed',
    );
    expect((await backend.invokeCommand('get_state')).usage).toEqual(withId);
  });
});
