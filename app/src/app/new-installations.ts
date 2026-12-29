import type { AppState, Installation } from './backend.types';

const STORAGE_KEY = 'snowman.seen-installations';

/** The message about installations that SnowMan has found since the last call, or empty. */
export function announceNewInstallations(state: AppState): string {
  const seen = readSeen();
  const unseen = state.installations.filter((game) => !seen.includes(game.id));
  if (!unseen.length || !remember(state.installations)) {
    // Without a memory the message would come back at every start.
    return '';
  }
  if (!state.activeInstallationId) {
    // The player is about to choose from the whole list.
    return '';
  }
  const places = unseen
    .filter((game) => game.isDetected && game.isFound && game.id !== state.activeInstallationId)
    .map(describePlace);
  return places.length
    ? `SnowRunner was also found ${places.join(' and ')}. Switch above the profile.`
    : '';
}

function describePlace(game: Installation): string {
  const folder = `in ${game.installPath}`;
  if (game.store === 'other') {
    return folder;
  }
  // The name for lists has the folder in brackets if two games have the same store.
  return `on ${game.name.replace(`(${game.installPath})`, () => folder)}`;
}

function readSeen(): string[] {
  try {
    const ids: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '[]');
    return Array.isArray(ids) ? ids : [];
  } catch {
    return [];
  }
}

function remember(installations: readonly Installation[]): boolean {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(installations.map((game) => game.id)));
    return true;
  } catch {
    return false;
  }
}
