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
const due: UsageData = { isOn: true, isNoticeDue: true, id: '', formerId: '' };
const withId: UsageData = { ...due, id: ID };
const off: UsageData = { isOn: false, isNoticeDue: false, id: '', formerId: '' };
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
    const [, action] = vi.mocked(reportOnScreen).mock.calls[0];
    action();
    expect(backend.callsTo('usage_notice_shown')).toHaveLength(1);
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

  it('says that doing nothing means on, and who gets what', () => {
    const text = oneLine(noticeSource);
    expect(text).toContain('If you do nothing, it stays on');
    expect(text).toContain('next start');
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
    expect(await set(true)).toEqual({ ...due, isNoticeDue: false });
  });

  it('can fail to save, and is off all the same', async () => {
    const { backend } = await start('unsaved');
    await expect(backend.invokeCommand('set_usage_data', { enabled: false })).rejects.toBeTruthy();
    expect((await backend.invokeCommand('get_state')).usage).toEqual({ ...off, formerId: ID });
  });
});
