import type { AppState, SessionPhase } from './backend.types';
import { hasNothingSelected } from './component-selection';
import { pluralise } from './display-format';
import { listInstalledMods, type InstalledMod } from './installed-mods';

export interface LaunchReadiness {
  canStartModded: boolean;
  canStartVanilla: boolean;
  /** Why launching is blocked, or what Start modded will do. */
  message: string;
  /** The fix is on the Settings page. */
  needsSettings: boolean;
}

const PHASE_TITLES: Readonly<Record<SessionPhase, string>> = {
  idle: 'Ready',
  deploying: 'Installing mods into the game',
  starting: 'Starting SnowRunner',
  running: 'SnowRunner is running',
  restoring: 'Restoring game files',
};

export function describePhase(phase: SessionPhase): string {
  return PHASE_TITLES[phase];
}

/** True if the mod would change the game on the next modded launch. */
export function isDeployable(item: InstalledMod): boolean {
  return (
    item.enabled &&
    item.mod.plan.strategy !== 'unsupported' &&
    !hasNothingSelected(item.mod.plan, item.selected)
  );
}

export function describeLaunchReadiness(state: AppState): LaunchReadiness {
  if (state.session.phase !== 'idle') {
    return blocked(state.session.message || describePhase(state.session.phase), false);
  }
  if (state.needsRestore) {
    return blocked('Mods from the last session are still in the game files.', false);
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

  const messages = [`${pluralise(active.length, 'mod')} will be active.`];
  const needsModsPath =
    !!state.modsPathProblem && active.some((item) => item.mod.plan.strategy === 'modioPak');
  if (needsModsPath) {
    messages.push('Some will not load, because the game does not use the chosen mods folder.');
  }
  return {
    canStartModded: true,
    canStartVanilla: true,
    message: messages.join(' '),
    needsSettings: needsModsPath,
  };
}

function onlyVanilla(message: string): LaunchReadiness {
  return { canStartModded: false, canStartVanilla: true, message, needsSettings: false };
}

function blocked(message: string, needsSettings: boolean): LaunchReadiness {
  return { canStartModded: false, canStartVanilla: false, message, needsSettings };
}
