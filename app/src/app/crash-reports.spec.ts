import '@angular/compiler';
import { Router } from '@angular/router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppStateStore } from './app-state.store';
import { createFakeBridges } from './backend.fake';
import { TestBridge, createStore, stubLocalStorage } from './backend.test-bridge';
import { createTestState } from './backend.test-data';
import type { AppState, CrashReportState, UsageData } from './backend.types';
import { CrashReportPanelComponent } from './crash-report-panel.component';
import panelHtml from './crash-report-panel.component.html?raw';
import settingsHtml from './settings-page.component.html?raw';
import { describeUiError, reportUiError } from './ui-error-report';
import { UsageNoticeComponent } from './usage-notice.component';
import noticeSource from './usage-notice.component.ts?raw';

vi.mock('./focus-rescue', () => ({ rescueFocus: vi.fn(), moveFocus: vi.fn() }));
vi.mock('./on-screen', () => ({ reportOnScreen: vi.fn() }));

const first: CrashReportState = { isOn: true, isSending: false, isNoticeDue: true };
const later: CrashReportState = { ...first, isSending: true };
const answered: CrashReportState = { ...later, isNoticeDue: false };
const off: CrashReportState = { isOn: false, isSending: false, isNoticeDue: false };
const usageFirst: UsageData = { ...first, id: '', formerId: '' };
const usageLater: UsageData = { ...later, id: '1.2', formerId: '' };

const withState = (
  usage: UsageData | null,
  crashReports: CrashReportState | null,
  revision = 0,
): AppState => createTestState([], { usage, crashReports, revision });

async function setUp(usage: UsageData | null, crashReports: CrashReportState | null) {
  const backend = new TestBridge()
    .on('get_state', () => withState(usage, crashReports))
    .on('usage_notice_shown', () => null);
  const { store: app, notifications } = createStore(AppStateStore, backend);
  await app.load();
  const navigateByUrl = vi.fn(async () => true);
  const providers = [
    { provide: AppStateStore, useValue: app },
    { provide: Router, useValue: { navigateByUrl } },
  ];
  const messages = () => notifications.notifications().map((entry) => entry.message);
  const notice = createStore(UsageNoticeComponent, backend, providers).store;
  const panel = createStore(CrashReportPanelComponent, backend, providers).store;
  return { app, backend, messages, notice, panel };
}

beforeEach(() => stubLocalStorage());
afterEach(() => vi.unstubAllGlobals());

describe('the notice', () => {
  it.each([
    [usageFirst, first, 'Usage data and crash reports are on'],
    [usageFirst, null, 'Usage data is on'],
    [null, first, 'Crash reports are on'],
    [{ ...usageLater, isNoticeDue: false }, first, 'Crash reports are on'],
    [usageFirst, off, 'Usage data is on'],
  ])('names what is on and not answered (%#)', async (usage, crashes, title) => {
    const { notice } = await setUp(usage, crashes);
    expect(notice['isDue']()).toBe(true);
    expect(notice['title']()).toBe(title);
  });

  it('is not there without anything to answer', async () => {
    expect((await setUp(null, answered)).notice['isDue']()).toBe(false);
    expect((await setUp(null, off)).notice['isDue']()).toBe(false);
    expect((await setUp(null, null)).notice['isDue']()).toBe(false);
  });

  it('says when each begins to be sent', async () => {
    const timing = async (usage: UsageData | null, crashes: CrashReportState | null) =>
      (await setUp(usage, crashes)).notice['timing']();
    expect(await timing(usageFirst, first)).toContain('Nothing is sent now');
    expect(await timing(null, later)).toContain('SnowMan sends it now');
    const mixed = await timing(usageLater, first);
    expect(mixed).toContain('SnowMan already sends usage data');
    expect(mixed).toContain('crash reports at its next start');
  });

  it.each([true, false])('answers for all that it names (%s)', async (isWanted) => {
    const { backend, notice } = await setUp(usageFirst, first);
    const usage = { ...usageFirst, isOn: isWanted, isNoticeDue: false };
    const crashes = { ...first, isOn: isWanted, isNoticeDue: false };
    backend.on('set_usage_data', () => withState(usage, first, 1));
    backend.on('set_crash_reports', () => withState(usage, crashes, 2));
    await notice['answer'](isWanted);
    expect(backend.callsTo('set_usage_data')).toEqual([{ enabled: isWanted }]);
    expect(backend.callsTo('set_crash_reports')).toEqual([{ enabled: isWanted }]);
    expect(notice['isDue']()).toBe(false);
  });

  it('leaves alone what it does not name', async () => {
    const { backend, notice } = await setUp({ ...usageLater, isNoticeDue: false }, first);
    backend.on('set_crash_reports', () => withState(usageLater, off, 1));
    await notice['answer'](false);
    expect(backend.callsTo('set_usage_data')).toEqual([]);
    expect(backend.callsTo('set_crash_reports')).toEqual([{ enabled: false }]);
  });

  it('says what a report holds and who gets it', () => {
    const text = noticeSource.replace(/\s+/g, ' ');
    expect(text).toContain('Sentry');
    expect(text).toContain('not the text of the error');
  });
});

describe('Crash reports in Settings', () => {
  it('is there only if this SnowMan can send them, and is never locked', () => {
    expect(settingsHtml.replace(/\s+/g, ' ')).toMatch(
      /@if \(store\.state\(\)\?\.crashReports\) { <section id="crash-reports"/,
    );
    expect(panelHtml).not.toMatch(/lockReason|isLocked|\[disabled\]/);
  });

  it('follows the state after a click, whatever became of it', async () => {
    const { backend, messages, panel } = await setUp(null, answered);
    backend.on('set_crash_reports', () => Promise.reject('Not saved.'));
    const checkbox = { checked: false } as HTMLInputElement;
    await panel['toggle'](checkbox);
    expect(backend.callsTo('set_crash_reports')).toEqual([{ enabled: false }]);
    expect(checkbox.checked).toBe(true);
    expect(messages()).toEqual(['Not saved.']);
  });

  it('says what is sent, what is not, and who receives it', () => {
    const text = panelHtml.replace(/\s+/g, ' ');
    for (const part of ['version', 'Windows 10 or 11', 'Sentry', 'IP address', 'Never sent']) {
      expect(text).toContain(part);
    }
    expect(text).not.toMatch(/anonym|consent/i);
  });
});

describe('an error in the window', () => {
  const failing = (stack: string, more: object = {}) =>
    Object.assign(new TypeError('C:\\Users\\Jane'), { stack, ...more });

  it('is described without its text', () => {
    const report = describeUiError(
      failing('TypeError: C:\\Users\\Jane\nis here\n    at a (http://x/main.js:1:2)', {
        code: -100,
      }),
    );
    expect(report).toEqual({
      name: 'TypeError',
      code: -100,
      stack: '    at a (http://x/main.js:1:2)',
      debugIds: {},
    });
  });

  it('is found inside a rejected promise', () => {
    const rejection = failing('    at a (http://x/main.js:1:2)');
    expect(describeUiError({ rejection })?.name).toBe('TypeError');
  });

  it('is none if it is only a text, as from the backend', () => {
    for (const other of ['Cannot read C:\\Users\\Jane', null, undefined, 5, { message: 'x' }]) {
      expect(describeUiError(other)).toBeNull();
    }
  });

  it('carries the ids of the source maps', () => {
    const ids = { 'Error\n    at http://tauri.localhost/main-A.js:1:300': 'the-id' };
    vi.stubGlobal('_sentryDebugIds', ids);
    expect(describeUiError(failing('    at a (b)'))?.debugIds).toEqual({ 'main-A.js': 'the-id' });
  });

  it('never causes another one', async () => {
    const backend = new TestBridge().on('report_ui_error', () => Promise.reject('no'));
    await expect(reportUiError(backend, failing('    at a (b)'))).resolves.toBeUndefined();
    await reportUiError(backend, 'a text');
    expect(backend.callsTo('report_ui_error')).toHaveLength(1);
  });
});

describe('the pretend backend', () => {
  it('has crash reports with the usage data, and remembers the choice', async () => {
    const { backend } = createFakeBridges('notice');
    expect((await backend.invokeCommand('get_state')).crashReports).toEqual(first);
    const { crashReports } = await backend.invokeCommand('set_crash_reports', { enabled: false });
    expect(crashReports).toEqual(off);
    expect(
      (await createFakeBridges('').backend.invokeCommand('get_state')).crashReports,
    ).toBeNull();
  });
});
