import type { KnownProfile, ModChange, ModChangeKind, OwnChange, UpdateWay } from './backend.types';
import { decodeHtmlEntities } from './html-entities';

export type ImportWay = UpdateWay | 'new';

export interface WayOption {
  way: ImportWay;
  label: string;
  hint: string;
}

const DAY = new Intl.DateTimeFormat('en-GB', { dateStyle: 'long' });
const TIME = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });

const CHANGES: Readonly<Record<Exclude<ModChangeKind, 'version' | 'order'>, string>> = {
  added: 'added',
  removed: 'taken out',
  switchedOn: 'switched on',
  switchedOff: 'switched off',
  options: 'other options',
  pinned: 'pinned to its version',
  unpinned: 'no longer pinned',
  file: 'another file, which you have to fetch yourself',
};

const OWN_CHANGES: Readonly<Record<Exclude<ModChangeKind, 'order'>, string>> = {
  file: 'you have another file',
  added: 'only you have it',
  removed: 'you took it out',
  version: 'you chose another version',
  switchedOn: 'you switched it on',
  switchedOff: 'you switched it off',
  options: 'you chose other options',
  pinned: 'you pinned your version',
  unpinned: 'you unpinned it',
};

/** The ways to import a shared profile, the most likely one first. */
export function listWays(known: KnownProfile | null): WayOption[] {
  const ways: WayOption[] = [];
  if (known?.changes.length) {
    const isUntouched = known.hasBase && !known.ownChanges.length;
    ways.push({
      way: 'match',
      label: isUntouched
        ? `Update “${known.name}”`
        : `Make “${known.name}” match the shared profile`,
      hint: 'The same mods, versions, order and options as the other players. Best for playing together.',
    });
    if (known.canMerge) {
      ways.push({
        way: 'merge',
        label: `Merge both in “${known.name}”`,
        hint: `${
          known.hasBase
            ? 'Takes what is new and keeps your own changes.'
            : 'Keeps the mods that only you have. For all others, the shared versions, order and options count.'
        } Playing together may not work until the others have the same mods.`,
      });
    }
  }
  ways.push({
    way: 'new',
    label: 'Make a new profile',
    hint: 'Your other profiles keep the mods and versions they have.',
  });
  return ways;
}

/** The way that is chosen at first. Null if the player has to decide. */
export function chooseWay(known: KnownProfile | null): ImportWay | null {
  if (!known) {
    return 'new';
  }
  if (!known.changes.length) {
    return null;
  }
  if (known.isOlder || !known.isCertain) {
    return 'new';
  }
  return known.hasBase ? 'match' : null;
}

/** Whether what the player chose still means the same after the shared profile was compared again. */
export function keepsWay(
  way: ImportWay | null,
  old: KnownProfile | null,
  now: KnownProfile | null,
): boolean {
  return !!way && old?.id === now?.id && listWays(now).some((option) => option.way === way);
}

/** How the shared profile and the one that is here belong together. `sharedAt` can be empty. */
export function describeKnown(
  known: KnownProfile,
  sharedAt: string,
): { text: string; isWarning: boolean } {
  const name = `“${known.name}”`;
  if (!known.changes.length) {
    return { text: `${name} already is like this shared profile.`, isWarning: false };
  }
  if (known.isOlder) {
    const [shared, own] = formatBoth(sharedAt, known.knownAt);
    const since = known.isChangedSince
      ? `you have changed yours since, on ${own}`
      : `yours was shared on ${own}`;
    const which = known.isCertain
      ? `This is an old version of ${name}.`
      : `You have a profile with the same name, ${name}, and this one is older.`;
    // One from another friend can be newer than the last one, and still have gone into this profile.
    const isIncluded = !known.isChangedSince && sharedAt > known.knownAt;
    const text = isIncluded
      ? `${name} already has what was new in this version, which was shared on ${shared}. It has changed since.`
      : `${which} It was shared on ${shared}, and ${since}.`;
    return { text, isWarning: true };
  }
  if (!known.isCertain) {
    return {
      text: `You have a profile with the same name, ${name}. SnowMan cannot tell whether it is the same one.`,
      isWarning: false,
    };
  }
  // Without both times, nobody knows whether it is newer. The same time means the same file.
  const isNewer = !known.isChangedSince && !!known.knownAt && sharedAt > known.knownAt;
  return {
    text: isNewer
      ? `This is a newer ${name}, shared on ${DAY.format(new Date(sharedAt))}.`
      : `You already have this profile: ${name}.`,
    isWarning: false,
  };
}

export function describeChange({ name, kind, from, to }: ModChange): string {
  const mod = decodeHtmlEntities(name);
  const [old, next] = [decodeHtmlEntities(from), decodeHtmlEntities(to)];
  switch (kind) {
    case 'order':
      return 'Another load order';
    case 'version':
      if (old && next && old !== next) {
        return `${mod}: version ${old} becomes ${next}`;
      }
      return `${mod}: another version${next && old !== next ? `, ${next}` : ''}`;
    case 'added':
      return `${[mod, next].filter(Boolean).join(' ')}: ${CHANGES.added}`;
    case 'removed':
      return `${[mod, old].filter(Boolean).join(' ')}: ${CHANGES.removed}`;
    default:
      return `${mod}: ${CHANGES[kind]}`;
  }
}

export function describeOwnChange({ name, kind }: OwnChange): string {
  return kind === 'order'
    ? 'You changed the load order'
    : `${decodeHtmlEntities(name)}: ${OWN_CHANGES[kind]}`;
}

/** What becomes of a change of the player. */
export function explainOwnChange({ kind, isKept }: OwnChange, way: ImportWay | null): string {
  if (way === 'match') {
    return 'Will be lost';
  }
  if (way !== 'merge') {
    return '';
  }
  if (isKept) {
    return 'Stays';
  }
  return kind === 'order'
    ? 'Replaced by the shared order'
    : 'Replaced, the other player changed it too';
}

/** Two dates, with the time if they are on the same day. */
function formatBoth(...times: [string, string]): [string, string] {
  const dates = times.map((time) => new Date(time));
  const [first, second] = dates.map((date) => DAY.format(date));
  if (first !== second) {
    return [first, second];
  }
  const [firstTime, secondTime] = dates.map((date) => TIME.format(date));
  return [`${first} at ${firstTime}`, `${second} at ${secondTime}`];
}
