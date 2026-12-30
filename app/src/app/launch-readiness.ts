import type { AppState, ReshadeProblem, SessionPhase } from './backend.types';
import { hasNothingSelected } from './component-selection';
import { capitalise, pluralise } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { listInstalledMods, type InstalledMod } from './installed-mods';
import {
  findActiveInstallation,
  nameActiveGame,
  nameLeftovers,
  nameSessionGame,
} from './installations';

/** Where both versions of ReShade are. */
export const RESHADE_PAGE = 'https://reshade.me';

export interface LaunchReadiness {
  canStartModded: boolean;
  canStartVanilla: boolean;
  /** Why launching is blocked, or what Start modded will do. */
  message: string;
  /** The fix is on the Settings page. */
  needsSettings: boolean;
  /** The player has to install ReShade, or its other version. */
  needsReshade: boolean;
}

export function describePhase(state: AppState): string {
  const game = nameSessionGame(state);
  const titles: Readonly<Record<SessionPhase, string>> = {
    idle: 'Ready',
    deploying: `Installing mods into ${game}`,
    starting: `Starting ${game}`,
    running: `${capitalise(game)} is running`,
    restoring: `Restoring ${state.onlyModsFolderLeft ? nameLeftovers(state) : game}`,
    waiting: 'Waiting for the other game',
  };
  return titles[state.session.phase];
}

/** True if the mod would change the game on the next modded launch. */
export function isDeployable(item: InstalledMod): boolean {
  return (
    item.enabled &&
    item.mod.plan.strategy !== 'unsupported' &&
    !hasNothingSelected(item.mod.plan, item.selected)
  );
}

export function describeReshadeProblem({ kind, mods }: ReshadeProblem): string {
  const [first, second] = mods.map((name) => `“${decodeHtmlEntities(name)}”`);
  const names =
    mods.length > 2
      ? `${first} and ${mods.length - 1} other mods`
      : second
        ? `${first} and ${second}`
        : first;
  const reason =
    kind === 'missing'
      ? 'there is no ReShade in the game folder'
      : 'the ReShade in the game folder is the normal version, which loads no add-ons';
  return `${names} will do nothing: ${reason}. Install the version with full add-on support.`;
}

export function describeLaunchReadiness(state: AppState): LaunchReadiness {
  if (state.session.phase !== 'idle') {
    return blocked(state.session.message || describePhase(state), false);
  }
  if (state.needsRestore) {
    const game = nameSessionGame(state);
    return blocked(
      state.onlyModsFolderLeft
        ? `${capitalise(game)} is back to normal, but the Mods folder still has mods from the last session.`
        : `Mods from the last session are still in ${game}.`,
      false,
    );
  }
  if (state.installations.length && !findActiveInstallation(state)) {
    return blocked('Choose the game to play first.', true);
  }
  if (!state.gameReady) {
    return blocked(state.gameProblem || 'SnowMan does not know where SnowRunner is yet.', true);
  }

  if (state.gameUpdate === 'waiting') {
    return onlyVanilla(
      'Steam has an update for SnowRunner, which replaces modded files. Install it before you start modded.',
    );
  }
  if (state.gameUpdate === 'running') {
    return onlyVanilla(
      'Steam has started to update SnowRunner. You can start modded when it is done.',
    );
  }

  const active = listInstalledMods(state).filter(isDeployable);
  if (!active.length) {
    return onlyVanilla('No active mods in this profile. Install or enable one to start modded.');
  }

  const messages = [
    `${pluralise(active.length, 'mod')} will be active in ${nameActiveGame(state)}.`,
  ];
  const needsModsPath =
    !!state.modsPathProblem && active.some((item) => item.mod.plan.strategy === 'modioPak');
  if (needsModsPath) {
    messages.push('Some will not load, because the game does not use the chosen mods folder.');
  }
  if (state.reshadeProblem) {
    messages.push(describeReshadeProblem(state.reshadeProblem));
  }
  return {
    canStartModded: true,
    canStartVanilla: true,
    message: messages.join(' '),
    needsSettings: needsModsPath,
    needsReshade: !!state.reshadeProblem,
  };
}

function onlyVanilla(message: string): LaunchReadiness {
  return {
    canStartModded: false,
    canStartVanilla: true,
    message,
    needsSettings: false,
    needsReshade: false,
  };
}

function blocked(message: string, needsSettings: boolean): LaunchReadiness {
  return {
    canStartModded: false,
    canStartVanilla: false,
    message,
    needsSettings,
    needsReshade: false,
  };
}
