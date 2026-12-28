import type { AppState, LibraryMod, Profile, ProfileMod } from './backend.types';
import { hasNothingSelected } from './component-selection';
import { decodeHtmlEntities } from './html-entities';

/** A mod of the active profile joined with its library entry. */
export interface InstalledMod extends ProfileMod {
  /** Position in the load order, starting at 0. */
  index: number;
  /** The version that the profile uses. */
  mod: LibraryMod;
  /** There is a newer version, and the profile did not pin this one. */
  canUpdate: boolean;
}

export type InstalledFilter = 'all' | 'enabled' | 'disabled' | 'attention';

export function findActiveProfile(state: AppState): Profile | null {
  return state.profiles.find((profile) => profile.id === state.activeProfileId) ?? null;
}

/** Lists the active profile's mods in load order. Entries the library has lost are skipped. */
export function listInstalledMods(state: AppState): InstalledMod[] {
  return (findActiveProfile(state)?.mods ?? []).flatMap((entry, index) => {
    const mod = state.library.find((candidate) => isSameVersion(candidate, entry));
    return mod ? [{ ...entry, index, mod, canUpdate: mod.updateAvailable && !entry.pinned }] : [];
  });
}

type VersionId = Pick<ProfileMod, 'key' | 'fileId'>;

const isSameVersion = (a: VersionId, b: VersionId) => a.key === b.key && a.fileId === b.fileId;

/** Usable mods that the active profile does not have, each in the version that it would get. */
export function listModsOutsideProfile(state: AppState): LibraryMod[] {
  const inProfile = new Set(findActiveProfile(state)?.mods.map((mod) => mod.key));
  const newest = new Map<string, LibraryMod>();
  for (const mod of state.library) {
    if (!inProfile.has(mod.key) && mod.fileId >= (newest.get(mod.key)?.fileId ?? 0)) {
      newest.set(mod.key, mod);
    }
  }
  return [...newest.values()].filter((mod) => mod.plan.strategy !== 'unsupported');
}

const findOtherProfiles = (state: AppState, profileId: string) =>
  state.profiles.filter((profile) => profile.id !== profileId);

export function isInOtherProfiles(state: AppState, profileId: string, key: string): boolean {
  return findOtherProfiles(state, profileId).some((profile) =>
    profile.mods.some((mod) => mod.key === key),
  );
}

/**
 * Whether no other profile uses this version, so that it is deleted when this one moves on. An update
 * takes the unpinned ones along (`isUpdate`), so then only pins count.
 */
export function isLastUse(
  state: AppState,
  profileId: string,
  entry: VersionId,
  isUpdate = false,
): boolean {
  return !findOtherProfiles(state, profileId).some((profile) =>
    profile.mods.some((mod) => isSameVersion(mod, entry) && (mod.pinned || !isUpdate)),
  );
}

export interface PinnedVersion {
  mod: LibraryMod;
  profileNames: string[];
}

/** The versions of a mod that are pinned in any profile. */
export function listPinnedVersions(state: AppState, key: string): PinnedVersion[] {
  return state.library
    .filter((mod) => mod.key === key)
    .map((mod) => ({
      mod,
      profileNames: state.profiles
        .filter((profile) =>
          profile.mods.some((entry) => entry.pinned && isSameVersion(entry, mod)),
        )
        .map((profile) => profile.name),
    }))
    .filter((version) => version.profileNames.length > 0);
}

/** Pinned versions that are deleted together with a profile. The last version of a mod is kept. */
export function listVersionsLostWith(state: AppState, profile: Profile): LibraryMod[] {
  return profile.mods
    .filter(
      (entry) =>
        entry.pinned &&
        isLastUse(state, profile.id, entry) &&
        isInOtherProfiles(state, profile.id, entry.key),
    )
    .flatMap((entry) => state.library.filter((mod) => isSameVersion(mod, entry)));
}

export function needsAttention(item: InstalledMod): boolean {
  return (
    item.canUpdate ||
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
