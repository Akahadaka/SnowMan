import type {
  AppState,
  AutoStart,
  GoingBackPhase,
  SaveCopy,
  SaveDifficulty,
  SaveFolder,
  SaveList,
  SaveReason,
  SavesStatus,
} from './backend.types';
import { formatMoment } from './save-copies';

/** How often the game saves while it runs. */
const GROWTH_MS = 20_000;
const STORE_MS = 3000;
const WORK_MS = 1000;
const MINUTE = 60;
const DAY = 24 * 60 * MINUTE;

const EARLIER_MODS = ['Longer Winch', 'Old Crane'];
const MODS_NOW = ['Longer Winch', 'Better Truck'];
const SLOTS = [1, 2, 3, 4];

/** What a copy is made of. The rest follows from its place in the history. */
interface FakeSave {
  id: string;
  slot: number;
  madeAt: number;
  reason: SaveReason;
  name: string;
  isReadable: boolean;
  map: string;
  rank: number;
  money: number;
  /** In metres, since the start of the career. */
  distance: number;
  difficulty: SaveDifficulty;
  career: number;
  isAfterGap: boolean;
  /** Null if unknown. */
  mods: string[] | null;
  /** The save that the slot held before. */
  parentId: string | null;
}

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
const unixNow = () => Math.floor(Date.now() / 1000);

/** The saves of one game. */
class FakeHistory {
  /** Newest first. */
  saves: FakeSave[] = [];
  /** What each slot holds now. */
  readonly current = new Map<number, string>();
  private nextId = 1;

  constructor(private readonly folderId: string) {}

  find(id: string | null | undefined): FakeSave | undefined {
    return this.saves.find((save) => save.id === id);
  }

  /** Adds a save that follows the one in the slot, and is like it where the patch says nothing. */
  add(slot: number, madeAt: number, patch: Partial<FakeSave> = {}): FakeSave {
    const parent = this.find(this.current.get(slot));
    const save: FakeSave = {
      map: 'Black River',
      rank: 1,
      money: 0,
      distance: 0,
      difficulty: 'normal',
      career: 1,
      mods: MODS_NOW,
      ...parent,
      isReadable: true,
      reason: 'saved',
      name: '',
      isAfterGap: false,
      ...patch,
      id: `${this.folderId}-${this.nextId++}`,
      slot,
      madeAt,
      parentId: parent?.id ?? null,
    };
    this.current.set(slot, save.id);
    this.saves = [save, ...this.saves].sort((a, b) => b.madeAt - a.madeAt);
    return save;
  }

  remove(save: FakeSave): void {
    this.saves = this.saves
      .filter((other) => other !== save)
      .map((other) => (other.parentId === save.id ? { ...other, parentId: save.parentId } : other));
  }

  list(): SaveCopy[] {
    const used = new Set<string>();
    for (const id of this.current.values()) {
      for (let save = this.find(id); save; save = this.find(save.parentId)) {
        used.add(save.id);
      }
    }
    return this.saves.map((save) => this.describe(save, used));
  }

  private describe(save: FakeSave, used: ReadonlySet<string>): SaveCopy {
    const { career, distance, mods, parentId, ...copy } = save;
    const parent = this.find(parentId);
    const before =
      parent?.career === career && parent.isReadable && copy.isReadable ? parent : null;
    const added = mods && parent?.mods ? mods.filter((mod) => !parent.mods?.includes(mod)) : [];
    const removed = mods && parent?.mods ? parent.mods.filter((mod) => !mods.includes(mod)) : [];
    return {
      ...copy,
      moneyChange: before ? copy.money - before.money : null,
      distanceChange: before ? distance - before.distance : null,
      isInFolder: this.current.get(copy.slot) === copy.id,
      isUndone: this.current.has(copy.slot) && !used.has(copy.id),
      isNewGame: !!parent && parent.career !== career,
      modChange: added.length || removed.length ? { added, removed, updated: [] } : null,
      areModsKnown: !!mods,
      modsOffNow: mods?.filter((mod) => !MODS_NOW.includes(mod)) ?? [],
      modsNewNow: mods ? MODS_NOW.filter((mod) => !mods.includes(mod)) : [],
    };
  }
}

/** Something of everything: undone saves, a gap, other mods, another career, damaged saves. */
function createLongHistory(folderId: string, now: number): FakeHistory {
  const history = new FakeHistory(folderId);

  const dam = { map: 'Smithville Dam', rank: 9, mods: null };
  history.add(1, now - 40 * DAY, { ...dam, money: 182_400, reason: 'found' });
  history.add(1, now - 12 * DAY, { money: 183_000, reason: 'mixed' });
  history.add(1, now - 12 * DAY + 20 * MINUTE, {
    career: 2,
    rank: 1,
    money: 0,
    map: 'Black River',
    mods: EARLIER_MODS,
  });
  history.add(1, now - 11 * DAY, { map: 'Burning Mill', money: 4300, distance: 9100 });

  let money = 0;
  let distance = 0;
  for (let day = 6; day >= 1; day--) {
    for (let i = 0; i < 28; i++) {
      money += i % 5 === 3 ? 650 * day : i % 11 === 9 ? -900 : 0;
      distance += i % 4 === 0 ? 0 : 340 + 95 * i;
      history.add(2, now - day * DAY + i * 3 * MINUTE, {
        money,
        distance,
        rank: 7 - day,
        map: ['Black River', 'Smithville Dam', 'Island Lake'][(day + Math.floor(i / 8)) % 3],
        mods: EARLIER_MODS,
        isAfterGap: i === 0 && day === 3,
        name: i === 27 && day === 2 ? 'All of Michigan, before the long haul' : '',
      });
    }
  }
  history.add(2, now - 75 * MINUTE, { mods: MODS_NOW, distance: distance + 1200 });
  const good = history.add(2, now - 52 * MINUTE, {
    name: 'Before the bridge',
    money: money + 2750,
    distance: distance + 6400,
  });
  history.add(2, now - 50 * MINUTE, { distance: distance + 6900 });
  history.add(2, now - 49 * MINUTE, { reason: 'beforeGoingBack', isReadable: false });
  history.current.set(2, good.id);
  history.add(2, now - 30 * MINUTE, { distance: distance + 9300, map: 'Island Lake' });
  history.add(2, now - 12 * MINUTE, { money: money + 5150, distance: distance + 13_800 });
  history.add(2, now - 3 * MINUTE);

  const valley = { difficulty: 'hard', map: 'White Valley', rank: 3 } as const;
  history.add(3, now - 9 * DAY, { ...valley, money: 1200, reason: 'found' });
  history.add(3, now - 9 * DAY + 4 * MINUTE, { distance: 2300, money: 700 });
  // Deleted in the game since.
  history.add(4, now - 20 * DAY, { map: 'us_mod_frozen_01', rank: 12, difficulty: 'newGamePlus' });
  history.current.delete(4);
  return history;
}

function createShortHistory(folderId: string, now: number): FakeHistory {
  const history = new FakeHistory(folderId);
  for (let i = 0; i < 12; i++) {
    history.add(1, now - 4 * DAY + i * 5 * MINUTE, {
      map: 'Lake Kovd',
      rank: 5,
      money: 30_000 + i * 450,
      distance: i * 1700,
    });
  }
  return history;
}

/**
 * Saves for the pretend backend. The game saves while it runs, and going back waits until it has
 * closed.
 */
export class FakeSaves {
  private status: SavesStatus = { revision: 1, goingBack: null, notice: null };
  private readonly histories = new Map<string, FakeHistory>();
  /** The one that the last save was put back in. */
  private doneFolder: SaveFolder | null = null;
  private isStartedWithWindows = false;
  /** The ids of the games from Epic that start SnowMan. */
  private readonly starters = new Set<string>();
  private wasIdle = true;
  private growth: ReturnType<typeof setInterval> | undefined;

  constructor(
    private readonly scenario: string,
    private readonly getState: () => AppState,
    private readonly emit: (status: SavesStatus) => void,
  ) {
    if (scenario === 'recovering' || scenario === 'stuck') {
      void this.recover();
    }
  }

  list(folderId: string | null): SaveList {
    this.growth ??= setInterval(() => this.grow(), GROWTH_MS);
    const folders = this.listFolders();
    const folder =
      folders.find(({ id }) => id === folderId) ??
      folders.find((candidate) => this.isActive(candidate)) ??
      folders.at(0);
    const history = folder ? this.historyOf(folder.id) : new FakeHistory('');
    const copies = history.list();
    return {
      folders,
      folderId: folder?.id ?? '',
      isRunning: !!folder && this.isRunning(folder),
      problem: '',
      slots: SLOTS.flatMap((slot) => {
        const last =
          history.find(history.current.get(slot)) ??
          history.saves.find((save) => save.slot === slot);
        return last
          ? [{ slot, isInUse: history.current.has(slot), difficulty: last.difficulty }]
          : [];
      }),
      lastSlot: copies.find((copy) => copy.isInFolder)?.slot ?? 0,
      copies,
      lastCopyAt: copies.at(0)?.madeAt ?? 0,
    };
  }

  getStatus(): SavesStatus {
    return this.status;
  }

  /** Here every save is stored already. */
  copyLast(folderId: string, slot: number): string {
    const id = this.historyOf(folderId).current.get(slot);
    if (!id) {
      throw `Slot ${slot} has no save in it.`;
    }
    return id;
  }

  name(id: string, name: string): null {
    this.findSave(id).save.name = name;
    this.change({});
    return null;
  }

  delete(id: string): null {
    const { history, save } = this.findSave(id);
    if (this.status.goingBack?.copyId === id) {
      throw 'SnowMan is going back to this save.';
    }
    history.remove(save);
    this.change({});
    return null;
  }

  goBack(id: string): SavesStatus {
    const { folder, save } = this.findSave(id);
    if (this.status.goingBack) {
      throw 'SnowMan is already going back to a save.';
    }
    const { slot, madeAt, map } = save;
    const isBusy = this.isBusy(folder);
    this.change({
      notice: null,
      goingBack: {
        phase: isBusy ? 'waitingForGame' : 'working',
        copyId: id,
        slot,
        madeAt,
        map,
        message: isBusy
          ? `Quit the game now, in any way you like. SnowMan then goes back to ${formatMoment(madeAt, unixNow())}.`
          : 'Putting the files in place.',
        canCancel: isBusy,
      },
    });
    if (!isBusy) {
      void this.putBack(id, false);
    }
    return this.status;
  }

  cancel(): SavesStatus {
    if (this.status.goingBack && !this.status.goingBack.canCancel) {
      throw 'It is too late to cancel this.';
    }
    return this.change({ goingBack: null });
  }

  giveUp(): null {
    const { goingBack } = this.status;
    if (goingBack?.phase !== 'recovering') {
      throw 'There is nothing to give up.';
    }
    const folder = this.listFolders()[0];
    if (this.isRunning(folder)) {
      throw 'Close the game first.';
    }
    const { slot } = goingBack;
    this.historyOf(folder.id).add(slot, unixNow(), { reason: 'mixed' });
    this.change({
      goingBack: null,
      notice: {
        isError: true,
        message: `Slot ${slot} may hold parts of two saves. Go back to a good save before you play.`,
        canStart: false,
      },
    });
    return null;
  }

  dismiss(): SavesStatus {
    return this.change({ notice: null });
  }

  getAutoStart(): AutoStart {
    const { installations } = this.getState();
    const hasSteam = installations.some((game) => game.store === 'steam');
    return {
      steamLaunchOption: hasSteam
        ? 'cmd /c (if exist "C:\\Users\\driver\\AppData\\Local\\SnowMan\\SnowMan.exe" start "" "C:\\Users\\driver\\AppData\\Local\\SnowMan\\SnowMan.exe" --background) & %command%'
        : '',
      isStartedWithWindows: this.isStartedWithWindows,
      epicStarters: installations
        .filter((game) => game.store === 'epic')
        .map(({ id, name }) => ({
          installationId: id,
          name,
          isOn: this.starters.has(id),
          problem:
            this.scenario === 'foreign'
              ? 'The game’s folder already has a version.dll that is not from SnowMan.'
              : '',
        })),
    };
  }

  startWithWindows(isEnabled: boolean): AutoStart {
    this.isStartedWithWindows = isEnabled;
    return this.getAutoStart();
  }

  startWithGame(installationId: string, isWanted: boolean): AutoStart {
    const starter = this.getAutoStart().epicStarters.find(
      (entry) => entry.installationId === installationId,
    );
    if (!starter) {
      throw 'This game is not from Epic.';
    }
    if (starter.problem) {
      throw starter.problem;
    }
    const { phase, game } = this.getState().session;
    if (phase !== 'idle' && game === starter.name) {
      throw 'Close the game first.';
    }
    if (isWanted) {
      this.starters.add(installationId);
    } else {
      this.starters.delete(installationId);
    }
    return this.getAutoStart();
  }

  /** Called after every change of the app's state. */
  followSession(): void {
    const { goingBack, notice } = this.status;
    const isIdle = this.getState().session.phase === 'idle';
    const isStarted = this.wasIdle && !isIdle;
    this.wasIdle = isIdle;
    if (goingBack?.phase === 'waitingForGame') {
      const { folder } = this.findSave(goingBack.copyId);
      if (!this.isBusy(folder)) {
        void this.waitForStore(goingBack.copyId);
      }
    } else if (notice && isStarted) {
      this.change({ notice: null });
    } else if (notice && !notice.isError && this.doneFolder) {
      const canStart = this.isActive(this.doneFolder);
      if (canStart !== notice.canStart) {
        this.change({ notice: { ...notice, canStart } });
      }
    }
  }

  private async waitForStore(id: string): Promise<void> {
    this.advance('waitingForStore', 'The game has closed. Waiting until its cloud is done.', true);
    await wait(STORE_MS);
    const { goingBack } = this.status;
    if (goingBack?.copyId !== id || goingBack.phase !== 'waitingForStore') {
      return;
    }
    if (this.isBusy(this.findSave(id).folder)) {
      this.change({
        goingBack: null,
        notice: {
          isError: true,
          message:
            'The game was started again, so SnowMan has not gone back to the earlier save. Choose it again if you still want it.',
          canStart: false,
        },
      });
    } else {
      this.advance('working', 'Putting the files in place.', false);
      await this.putBack(id, true);
    }
  }

  private async putBack(id: string, hasPlayed: boolean): Promise<void> {
    await wait(WORK_MS);
    const { folder, history, save } = this.findSave(id);
    if (hasPlayed) {
      history.add(save.slot, unixNow(), { reason: 'beforeGoingBack' });
    }
    history.current.set(save.slot, id);
    this.doneFolder = folder;
    this.change({
      goingBack: null,
      notice: {
        isError: false,
        message: `Done. Slot ${save.slot} is back at ${formatMoment(save.madeAt, unixNow())}.`,
        canStart: this.isActive(folder),
      },
    });
  }

  private async recover(): Promise<void> {
    const isStuck = this.scenario === 'stuck';
    this.status = {
      ...this.status,
      goingBack: {
        phase: 'recovering',
        copyId: '',
        slot: 2,
        madeAt: unixNow() - 9 * MINUTE,
        map: 'Black River',
        message: isStuck
          ? 'Do not start the game yet. SnowMan was interrupted while it went back, and cannot put slot 2 back yet: a file is in use.'
          : 'SnowMan was interrupted while it went back. It puts the slot back as it was.',
        canCancel: false,
      },
    };
    if (isStuck) {
      return;
    }
    await wait(2 * STORE_MS);
    if (this.status.goingBack?.phase !== 'recovering') {
      return;
    }
    this.change({
      goingBack: null,
      notice: {
        isError: true,
        message: 'Going back was interrupted. Slot 2 is as it was before. Choose the save again.',
        canStart: false,
      },
    });
  }

  private grow(): void {
    const folder = this.listFolders().find((candidate) => this.isRunning(candidate));
    if (!folder || !this.getState().settings.copySaves) {
      return;
    }
    const history = this.historyOf(folder.id);
    const last = history.saves.find((save) => history.current.get(save.slot) === save.id);
    if (last) {
      const { slot, money, distance } = last;
      history.add(slot, unixNow(), { money: money + 350, distance: distance + 420 });
      this.change({});
    }
  }

  private advance(phase: GoingBackPhase, message: string, canCancel: boolean): void {
    const { goingBack } = this.status;
    this.change({ goingBack: goingBack && { ...goingBack, phase, message, canCancel } });
  }

  private change(patch: Partial<SavesStatus>): SavesStatus {
    this.status = { ...this.status, ...patch, revision: this.status.revision + 1 };
    this.emit(this.status);
    return this.status;
  }

  private listFolders(): SaveFolder[] {
    return this.scenario === 'empty'
      ? []
      : this.getState()
          .installations.filter((game) => game.store !== 'other')
          .map(({ id, name, phrase }) => ({ id: `saves-${id}`, name, phrase }));
  }

  private isActive(folder: SaveFolder): boolean {
    return folder.id === `saves-${this.getState().activeInstallationId}`;
  }

  private isRunning(folder: SaveFolder): boolean {
    const { phase, game } = this.getState().session;
    return (phase === 'starting' || phase === 'running') && game === folder.name;
  }

  /** A session is open that the saves of this game belong to. */
  private isBusy(folder: SaveFolder): boolean {
    const { phase, game } = this.getState().session;
    return phase !== 'idle' && phase !== 'waiting' && game === folder.name;
  }

  private historyOf(folderId: string): FakeHistory {
    let history = this.histories.get(folderId);
    if (!history) {
      const isFirst = folderId === this.listFolders().at(0)?.id;
      history = (isFirst ? createLongHistory : createShortHistory)(folderId, unixNow());
      this.histories.set(folderId, history);
    }
    return history;
  }

  private findSave(id: string): { folder: SaveFolder; history: FakeHistory; save: FakeSave } {
    for (const folder of this.listFolders()) {
      const history = this.historyOf(folder.id);
      const save = history.find(id);
      if (save) {
        return { folder, history, save };
      }
    }
    throw 'This save is no longer there.';
  }
}
