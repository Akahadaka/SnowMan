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

  const count = listInstalledMods(state).filter(isDeployable).length;
  return {
    canStartModded: count > 0,
    canStartVanilla: true,
    message:
      count > 0
        ? `${pluralise(count, 'mod')} will be active.`
        : 'No active mods in this profile. Install or enable one to start modded.',
    needsSettings: false,
  };
}

function blocked(message: string, needsSettings: boolean): LaunchReadiness {
  return { canStartModded: false, canStartVanilla: false, message, needsSettings };
}
