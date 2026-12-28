import type { AppState, Installation } from './backend.types';

export function findActiveInstallation(state: AppState): Installation | null {
  return state.installations.find((game) => game.id === state.activeInstallationId) ?? null;
}

/** What sentences call the active installation, for example “the Steam game”. */
export function nameActiveGame(state: AppState): string {
  return findActiveInstallation(state)?.phrase ?? 'the game';
}

/** As {@link nameActiveGame}, for the installation that an open or unfinished session changed. */
export function nameSessionGame(state: AppState): string {
  return state.session.phrase || nameActiveGame(state);
}

/** What the last session has left to put back. */
export function nameLeftovers(state: AppState): string {
  return state.onlyModsFolderLeft ? 'the Mods folder' : `the files of ${nameSessionGame(state)}`;
}

export function describeInstallation(game: Installation): string {
  return game.isFound ? game.name : `${game.name} (not found)`;
}

/** Why another installation cannot be used now, or empty. */
export function describeSwitchLock(state: AppState): string {
  if (state.session.phase !== 'idle') {
    return 'You can switch when the game session has ended.';
  }
  return state.needsRestore ? `Restore ${nameLeftovers(state)} first. Then you can switch.` : '';
}

/**
 * `choose`: SnowMan has to ask which game to use. `repair`: the one in use does not work.
 *
 * What an earlier session left behind comes first, because the first page cannot show it.
 */
export type SetupStep = 'choose' | 'repair' | 'none';

export function findSetupStep(state: AppState | null): SetupStep {
  if (!state || state.session.phase !== 'idle' || state.needsRestore) {
    return 'none';
  }
  if (!findActiveInstallation(state)) {
    return 'choose';
  }
  return state.gameReady ? 'none' : 'repair';
}
