import type { SaveCopy, SaveFolder, SaveList, SavesStatus } from './backend.types';

export const steamSaves: SaveFolder = {
  id: 'steam-7',
  name: 'Steam',
  phrase: 'the Steam game',
};
export const epicSaves: SaveFolder = { id: 'epic-7', name: 'Epic', phrase: 'the Epic game' };

/** Unix seconds of a moment in December 2026 on this computer's clock, whatever its time zone. */
export const localTime = (day: number, hour: number, minute: number): number =>
  new Date(2026, 11, day, hour, minute).getTime() / 1000;

export function createTestCopy(id: string, patch: Partial<SaveCopy> = {}): SaveCopy {
  return {
    id,
    slot: 2,
    madeAt: localTime(28, 16, 44),
    reason: 'saved',
    name: '',
    isReadable: true,
    map: 'Black River',
    rank: 1,
    money: 2750,
    difficulty: 'normal',
    moneyChange: null,
    distanceChange: null,
    isInFolder: false,
    isUndone: false,
    isAfterGap: false,
    isNewGame: false,
    modChange: null,
    areModsKnown: true,
    modsOffNow: [],
    modsNewNow: [],
    ...patch,
  };
}

export function createTestSaves(copies: SaveCopy[] = [], patch: Partial<SaveList> = {}): SaveList {
  return {
    folders: [steamSaves],
    folderId: steamSaves.id,
    isRunning: false,
    problem: '',
    slots: [
      { slot: 1, isInUse: true, difficulty: 'normal' },
      { slot: 2, isInUse: true, difficulty: 'normal' },
    ],
    lastSlot: 2,
    copies,
    lastCopyAt: copies.at(0)?.madeAt ?? 0,
    ...patch,
  };
}

export function createTestStatus(revision: number, patch: Partial<SavesStatus> = {}): SavesStatus {
  return { revision, goingBack: null, notice: null, ...patch };
}
