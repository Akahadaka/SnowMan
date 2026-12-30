import { signal } from '@angular/core';
import { beforeEach, describe, expect, it } from 'vitest';
import { deferred } from './backend.test-bridge';
import { createTestMod, createTestState } from './backend.test-data';
import type { AppState, ImportInspection } from './backend.types';
import { ModImport, NEW_MOD } from './mod-import';

const PAGE = 'https://www.nexusmods.com/snowrunner/mods/81';
const inspection = (patch: Partial<ImportInspection> = {}): ImportInspection => ({
  name: 'Hud 2',
  pageError: '',
  sameName: [],
  samePage: [],
  ...patch,
});

describe('ModImport', () => {
  let state: AppState;
  let imports: unknown[];
  let answer: (page: string) => ImportInspection | null | Promise<ImportInspection | null>;

  const start = () =>
    new ModImport('C:\\Hud 2.zip', {
      state: signal(state),
      inspectImport: async (_path, page) => answer(page),
      importLocalMod: async (...params) => {
        imports.push(params);
        return true;
      },
    });

  beforeEach(() => {
    state = createTestState([
      createTestMod('modio-1', { modioId: 1 }),
      createTestMod('truck', { name: 'Truck' }),
      createTestMod('hud', { name: 'Hud &amp; more' }),
    ]);
    imports = [];
    answer = () => inspection();
  });

  it('is a new mod without a page, unless the player says otherwise', async () => {
    const form = start();
    await form.setPage('');
    expect(form.choice()).toBe(NEW_MOD);
    expect(form.reason()).toBe('');
    expect(await form.submit()).toBe('done');
    expect(imports).toEqual([['C:\\Hud 2.zip', null, '']]);
  });

  it('can take the place of an imported mod only', async () => {
    state.profiles[0].mods = state.profiles[0].mods.filter((mod) => mod.key !== 'truck');
    const form = start();
    await form.setPage('');
    expect(form.options()).toEqual([
      { key: 'truck', name: 'Truck', isInProfile: false },
      { key: 'hud', name: 'Hud & more', isInProfile: true },
    ]);
    form.choose('truck');
    await form.submit();
    expect(imports).toEqual([['C:\\Hud 2.zip', 'truck', '']]);
  });

  it('asks when there is a mod with the same name', async () => {
    answer = () => inspection({ sameName: ['hud'] });
    const form = start();
    await form.setPage('');
    expect(form.choice()).toBeNull();
    expect(form.options()[0].key).toBe('hud');
    expect(form.reason()).toBe(
      'You already have “Hud & more”. Is this a new version of it, or a different mod?',
    );
    expect(await form.submit()).toBe('needsChoice');
    expect(imports).toEqual([]);
    form.choose(NEW_MOD);
    expect(await form.submit()).toBe('done');
  });

  it('asks when the page is that of another mod, and stops asking when it is not', async () => {
    answer = (page) => inspection({ samePage: page === PAGE ? ['truck'] : [] });
    const form = start();
    await form.setPage('');
    await form.setPage(PAGE);
    expect(form.choice()).toBeNull();
    expect(form.reason()).toBe(
      '“Truck” has the same page. Is this a new version of it, or a different mod?',
    );
    await form.setPage('');
    expect(form.choice()).toBe(NEW_MOD);
    expect(form.reason()).toBe('');
  });

  it('names several mods that it could be', async () => {
    answer = () => inspection({ sameName: ['hud'], samePage: ['hud', 'truck'] });
    const form = start();
    await form.setPage(PAGE);
    expect(form.options().map((option) => option.key)).toEqual(['hud', 'truck']);
    expect(form.reason()).toBe(
      'You already have “Hud & more”. “Truck” has the same page. Is this a new version of one of them, or a different mod?',
    );
  });

  it('never clears a choice that the player has made', async () => {
    answer = (page) => inspection({ samePage: page ? ['truck'] : [] });
    const form = start();
    await form.setPage('');
    form.choose('hud');
    await form.setPage(PAGE);
    expect(form.choice()).toBe('hud');
    form.choose(NEW_MOD);
    await form.setPage(PAGE);
    expect(form.choice()).toBe(NEW_MOD);
  });

  it('complains about a page when the player is done with it, not while they type', async () => {
    answer = (page) => inspection({ pageError: page ? 'Not a page.' : '' });
    const form = start();
    await form.setPage('https');
    expect(form.pageError()).toBe('');
    form.checkPage();
    expect(form.pageError()).toBe('Not a page.');
    await form.setPage('https:');
    expect(form.pageError()).toBe('');
    expect(await form.submit()).toBe('needsPage');
    expect(form.pageError()).toBe('Not a page.');
    expect(imports).toEqual([]);
  });

  it('ignores an answer about an older address, and waits for the one that counts', async () => {
    const slow = deferred<ImportInspection>();
    const last = deferred<ImportInspection>();
    answer = (page) => (page === PAGE ? last.promise : slow.promise);
    const form = start();
    void form.setPage('https:');
    void form.setPage(PAGE);
    const submitted = form.submit();
    last.resolve(inspection({ samePage: ['truck'] }));
    slow.resolve(inspection({ pageError: 'Not a page.' }));
    expect(await submitted).toBe('needsChoice');
    expect(form.pageError()).toBe('');
  });

  it('fails if the file cannot be looked at', async () => {
    answer = () => null;
    const form = start();
    await form.setPage('');
    expect(form.inspection()).toBeNull();
    expect(await form.submit()).toBe('failed');
    expect(imports).toEqual([]);
  });
});
