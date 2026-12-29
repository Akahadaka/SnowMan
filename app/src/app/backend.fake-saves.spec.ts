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
    const id = await invoke('copy_last_save', { folderId: first.folderId, slot: 2 });
    expect(slotTwo(await list()).find((copy) => copy.isInFolder)).toMatchObject({ id, name: '' });
    await invoke('name_save_copy', { id, name: 'Mine' });
    expect(slotTwo(await list()).find((copy) => copy.isInFolder)?.name).toBe('Mine');
    await invoke('delete_save_copy', { id: first.copies[1].id });
    expect((await list()).copies).toHaveLength(first.copies.length - 1);
  });

  it('can be started only while their game is the active one', async () => {
    const { invoke, list, statuses } = await start('two');
    await invoke('go_back_to_save', { id: slotTwo(await list())[3].id });
    await vi.advanceTimersByTimeAsync(3000);
    expect(statuses.at(-1)?.notice?.canStart).toBe(true);
    const { activeInstallationId, installations } = await invoke('get_state');
    const other = installations.find((game) => game.id !== activeInstallationId);
    await invoke('select_installation', { id: other?.id ?? '' });
    expect(statuses.at(-1)?.notice).toMatchObject({ isError: false, canStart: false });
    await invoke('select_installation', { id: activeInstallationId });
    expect(statuses.at(-1)?.notice?.canStart).toBe(true);
  });

  it.each(['recovering', 'stuck'])('can be left as they are (%s)', async (scenario) => {
    const { invoke, list } = await start(scenario);
    expect((await invoke('saves_status')).goingBack?.phase).toBe('recovering');
    await invoke('give_up_going_back');
    // Nothing that was still under way may change this.
    await vi.advanceTimersByTimeAsync(60_000);
    const { goingBack, notice } = await invoke('saves_status');
    expect(goingBack).toBeNull();
    expect(notice).toMatchObject({ isError: true, canStart: false });
    expect(notice?.message).toContain('Slot 2 may hold parts of two saves');
    expect(slotTwo(await list())[0]).toMatchObject({ reason: 'mixed', isInFolder: true, name: '' });
    await expect(invoke('give_up_going_back')).rejects.toContain('nothing');
  });

  it('are repaired in one scenario, and not in the other', async () => {
    const repaired = await start('recovering');
    await vi.advanceTimersByTimeAsync(60_000);
    expect((await repaired.invoke('saves_status')).goingBack).toBeNull();
    vi.useRealTimers();
    const stuck = await start('stuck');
    await vi.advanceTimersByTimeAsync(60_000);
    expect((await stuck.invoke('saves_status')).goingBack?.phase).toBe('recovering');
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

  it('can be copied whenever the game from Epic starts', async () => {
    const { invoke } = await start('two');
    const { epicStarters } = await invoke('auto_start');
    expect(epicStarters).toEqual([
      { installationId: 'epic', name: 'Epic', isOn: false, problem: '' },
    ]);
    const change = { installationId: 'epic', isWanted: true };
    expect((await invoke('start_with_game', change)).epicStarters[0].isOn).toBe(true);
    expect((await invoke('auto_start')).epicStarters[0].isOn).toBe(true);
    vi.useRealTimers();
    expect((await (await start('')).invoke('auto_start')).epicStarters).toEqual([]);
  });

  it('cannot be if the game has a version.dll of somebody else', async () => {
    const { invoke } = await start('foreign');
    const { problem } = (await invoke('auto_start')).epicStarters[0];
    expect(problem).toContain('version.dll');
    await expect(
      invoke('start_with_game', { installationId: 'epic', isWanted: true }),
    ).rejects.toBe(problem);
  });

  it('are copied or not, also while no game is chosen', async () => {
    const { invoke } = await start('choose');
    const { settings } = await invoke('get_state');
    const state = await invoke('update_settings', { settings: { ...settings, copySaves: false } });
    expect(state.settings.copySaves).toBe(false);
  });
});
