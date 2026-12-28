import type { DetectedGame, Settings, StoreId } from './backend.types';

export const STORE_NAMES: Readonly<Record<StoreId, string>> = {
  steam: 'Steam',
  epic: 'Epic Games Store',
  other: 'Other store',
};

/** Guesses the store from an install path. Settings lets the user correct it. */
export function guessStore(installPath: string): StoreId {
  const path = installPath.toLowerCase();
  if (path.includes('steamapps')) {
    return 'steam';
  }
  return path.includes('epic') ? 'epic' : 'other';
}

/**
 * The settings for playing the copy of the game from another store, or `null` if none was found.
 *
 * A mods folder that the user chose stays, unless the game does not use it.
 */
export function settingsForStore(
  store: StoreId,
  games: readonly DetectedGame[],
  current: Settings,
  isModsPathWrong: boolean,
): DetectedGame | null {
  const own = games.filter((game) => game.store === store);
  const game = own.find((copy) => copy.installPath === current.installPath) ?? own.at(0);
  if (!game) {
    return null;
  }
  const keepsModsPath = current.modsPath && !isModsPathWrong;
  return { ...game, modsPath: keepsModsPath ? current.modsPath : game.modsPath };
}
