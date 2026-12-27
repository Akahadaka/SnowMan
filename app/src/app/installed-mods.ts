import type { AppState, LibraryMod, Profile, ProfileMod } from './backend.types';
import { hasNothingSelected } from './component-selection';
import { decodeHtmlEntities } from './html-entities';

/** A mod of the active profile joined with its library entry. */
export interface InstalledMod extends ProfileMod {
  /** Position in the load order, starting at 0. */
  index: number;
  mod: LibraryMod;
}

export type InstalledFilter = 'all' | 'enabled' | 'disabled' | 'attention';

export function findActiveProfile(state: AppState): Profile | null {
  return state.profiles.find((profile) => profile.id === state.activeProfileId) ?? null;
}

/** Lists the active profile's mods in load order. Entries the library has lost are skipped. */
export function listInstalledMods(state: AppState): InstalledMod[] {
  const library = new Map(state.library.map((mod) => [mod.key, mod]));

  return (findActiveProfile(state)?.mods ?? []).flatMap((entry, index) => {
    const mod = library.get(entry.key);
    return mod ? [{ ...entry, index, mod }] : [];
  });
}

/** Usable library mods that the active profile does not have. */
export function listModsOutsideProfile(state: AppState): LibraryMod[] {
  const inProfile = new Set(findActiveProfile(state)?.mods.map((mod) => mod.key));
  return state.library.filter(
    (mod) => !inProfile.has(mod.key) && mod.plan.strategy !== 'unsupported',
  );
}

export function needsAttention(item: InstalledMod): boolean {
  return (
    item.mod.updateAvailable ||
    item.mod.plan.strategy === 'unsupported' ||
    item.mod.plan.warnings.length > 0 ||
    hasNothingSelected(item.mod.plan, item.selected)
  );
}

/** Every word of `text` must appear in the mod's name, author or tags. */
export function filterInstalledMods(
  mods: readonly InstalledMod[],
  text: string,
  filter: InstalledFilter = 'all',
): InstalledMod[] {
  const words = text.toLocaleLowerCase('en-GB').split(/\s+/).filter(Boolean);

  return mods.filter((item) => {
    if (filter === 'enabled' && !item.enabled) {
      return false;
    }
    if (filter === 'disabled' && item.enabled) {
      return false;
    }
    if (filter === 'attention' && !needsAttention(item)) {
      return false;
    }

    const haystack = decodeHtmlEntities(
      [item.mod.name, item.mod.author, ...item.mod.tags].join('\n'),
    ).toLocaleLowerCase('en-GB');
    return words.every((word) => haystack.includes(word));
  });
}
