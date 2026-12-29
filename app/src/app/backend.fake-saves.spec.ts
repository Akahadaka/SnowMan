import { afterEach, describe, expect, it, vi } from 'vitest';
import type { BackendBridge } from './backend.bridge';
import { createFakeBridges } from './backend.fake';
import type { SaveCopy, SaveList, SavesStatus } from './backend.types';

/** Every answer takes a moment, so the time has to be moved along. */
async function start(scenario: string) {
  vi.useFakeTimers();
  const backend = createFakeBridges(scenario).backend;
  const statuses: SavesStatus[] = [];
  await backend.listenTo('saves-changed', (status) => void statuses.push(status));
  const invoke: BackendBridge['invokeCommand'] = async (name, ...params) => {
    const answer = backend.invokeCommand(name, ...params);
    answer.catch(() => undefined);
    await vi.advanceTimersByTimeAsync(100);
    return answer;
  };
  const list = () => invoke('list_saves', { folderId: null });
  return { backend, invoke, list, statuses };
}

const slotTwo = (list: SaveList) => list.copies.filter((copy) => copy.slot === 2);

afterEach(() => void vi.useRealTimers());

describe('the saves of the development fake', () => {
  it.each<[string, (copy: SaveCopy) => boolean]>([
    ['undone', (copy) => copy.isUndone],
    ['after a gap', (copy) => copy.isAfterGap],
    ['of a new game', (copy) => copy.isNewGame],
    ['unreadable', (copy) => !copy.isReadable],
    ['named', (copy) => !!copy.name],
    ['after a change of mods', (copy) => !!copy.modChange],
    ['with a mod that is off now', (copy) => copy.modsOffNow.length > 0],
    ['without a mod that is new now', (copy) => copy.modsNewNow.length > 0],
    ['from before going back', (copy) => copy.reason === 'beforeGoingBack'],
    ['possibly mixed', (copy) => copy.reason === 'mixed'],
  ])('have one that is %s', async (_, isSpecial) => {
    expect((await (await start('')).list()).copies.some(isSpecial)).toBe(true);
  });

  it('are many, the newest first, in several slots', async () => {
    const list = await (await start('')).list();
    expect(list.slots.length).toBeGreaterThan(2);
    expect(list.slots.some((slot) => slot.difficulty === 'hard')).toBe(true);
    expect(list.copies.length).toBeGreaterThan(150);
    const times = list.copies.map((copy) => copy.madeAt);
    expect(times).toEqual([...times].sort((a, b) => b - a));
    expect(slotTwo(list).filter((copy) => copy.isInFolder)).toHaveLength(1);
  });

  it('go back at once, and mark what was undone', async () => {
    const { invoke, list, statuses } = await start('');
    const target = slotTwo(await list()).filter((copy) => !copy.isUndone)[3];
    await invoke('go_back_to_save', { id: target.id });
    await vi.advanceTimersByTimeAsync(3000);
    expect(statuses.at(-1)).toMatchObject({ goingBack: null, notice: { canStart: true } });
    const after = slotTwo(await list());
    expect(after.find((copy) => copy.isInFolder)?.id).toBe(target.id);
    expect(after[0].isUndone).toBe(true);
    expect((await invoke('dismiss_save_notice')).notice).toBeNull();
  });

  it('wait for a game that runs, grow meanwhile, and can be cancelled', async () => {
    const { backend, invoke, list } = await start('running');
    const before = await list();
    expect(before.isRunning).toBe(true);
    await vi.advanceTimersByTimeAsync(60_000);
    expect((await list()).copies.length).toBeGreaterThan(before.copies.length);

    const { id } = slotTwo(before)[2];
    const waiting = await invoke('go_back_to_save', { id });
    expect(waiting.goingBack).toMatchObject({ phase: 'waitingForGame', canCancel: true });
    expect((await invoke('cancel_going_back')).goingBack).toBeNull();

    await invoke('go_back_to_save', { id });
    void backend.invokeCommand('restore_game');
    await vi.advanceTimersByTimeAsync(10_000);
    expect((await invoke('saves_status')).goingBack).toBeNull();
    expect(slotTwo(await list()).find((copy) => copy.isInFolder)?.id).toBe(id);
  });

  it('wait also while the game is started', async () => {
    const { backend, invoke, list } = await start('');
    const { id } = slotTwo(await list())[2];
    void backend.invokeCommand('launch_game', { modded: true });
    await vi.advanceTimersByTimeAsync(500);
    expect((await invoke('get_state')).session.phase).toBe('deploying');
    const { goingBack } = await invoke('go_back_to_save', { id });
    expect(goingBack?.phase).toBe('waitingForGame');
  });

  it('stay as they are if the game is started again before its cloud is done', async () => {
    const { backend, invoke, list } = await start('running');
    const { id } = slotTwo(await list())[2];
    await invoke('go_back_to_save', { id });
    void backend.invokeCommand('restore_game');
    await vi.advanceTimersByTimeAsync(2000);
    expect((await invoke('saves_status')).goingBack?.phase).toBe('waitingForStore');
    void backend.invokeCommand('launch_game', { modded: true });
    await vi.advanceTimersByTimeAsync(10_000);
    expect(await invoke('saves_status')).toMatchObject({
      goingBack: null,
      notice: { isError: true, canStart: false },
    });
    expect(slotTwo(await list()).find((copy) => copy.isInFolder)?.id).not.toBe(id);
  });

  it('can be kept, named and deleted', async () => {
    const { invoke, list } = await start('');
    const first = await list();
    await invoke('keep_last_save', { folderId: first.folderId, slot: 2, name: 'Mine' });
    expect(slotTwo(await list()).find((copy) => copy.isInFolder)?.name).toBe('Mine');
    await invoke('delete_save_copy', { id: first.copies[1].id });
    expect((await list()).copies).toHaveLength(first.copies.length - 1);
  });

  it('belong to one game each, and there are none without a game', async () => {
    const { invoke, list } = await start('two');
    const { folders, folderId } = await list();
    expect(folders.map((folder) => folder.name)).toEqual(['Steam', 'Epic']);
    expect(folderId).toBe(folders[0].id);
    const epic = await invoke('list_saves', { folderId: folders[1].id });
    expect(epic.folderId).toBe(folders[1].id);
    vi.useRealTimers();
    expect((await (await start('empty')).list()).folders).toEqual([]);
  });

  it('are copied or not, also while no game is chosen', async () => {
    const { invoke } = await start('choose');
    const { settings } = await invoke('get_state');
    const state = await invoke('update_settings', { settings: { ...settings, copySaves: false } });
    expect(state.settings.copySaves).toBe(false);
  });
});
