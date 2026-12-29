import type {
  SaveCopy,
  SaveDifficulty,
  SaveModChange,
  SaveReason,
  SaveSlot,
} from './backend.types';
import { formatTimeSince } from './display-format';
import { decodeHtmlEntities } from './html-entities';

const MAX_NAME_LENGTH = 60;

const DIFFICULTY_LABELS: Readonly<Record<SaveDifficulty, string>> = {
  normal: '',
  hard: 'Hard',
  newGamePlus: 'New Game+',
};

const REASON_LABELS: Readonly<Record<SaveReason, string>> = {
  saved: '',
  found: '',
  beforeGoingBack: 'Before going back',
  mixed: 'Possibly mixed: it may hold parts of two saves',
};

const TIME = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });
const PRECISE_TIME = new Intl.DateTimeFormat('en-GB', { timeStyle: 'medium' });
const DAY = new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });
const DAY_WITH_YEAR = new Intl.DateTimeFormat('en-GB', { dateStyle: 'long' });
const SHORT_DAY = new Intl.DateTimeFormat('en-GB', { dateStyle: 'medium' });

export interface SaveEntry {
  copy: SaveCopy;
  /** Another save of the slot is from the same minute. */
  needsSeconds: boolean;
  /** Shown under it: how its mods differ from those of the next save in the list. */
  modChanges: string[];
}

export interface SaveDay {
  /** Unix seconds of its first moment. */
  start: number;
  label: string;
  entries: SaveEntry[];
}

/** The first moment of the day on this computer's clock. Everything here is in Unix seconds. */
export function startOfDay(seconds: number): number {
  return new Date(seconds * 1000).setHours(0, 0, 0, 0) / 1000;
}

export function formatTime(seconds: number, withSeconds = false): string {
  return (withSeconds ? PRECISE_TIME : TIME).format(seconds * 1000);
}

/** Autosaves can be 30 seconds apart. Then only the seconds tell them apart. */
export function sharesMinute({ id, slot, madeAt }: SaveCopy, copies: SaveCopy[]): boolean {
  const minute = Math.floor(madeAt / 60);
  return copies.some(
    (other) => other.id !== id && other.slot === slot && Math.floor(other.madeAt / 60) === minute,
  );
}

/** The time, with the day if that is not today: “21:08 yesterday”. */
export function formatMoment(seconds: number, now: number, withSeconds = false): string {
  const today = startOfDay(now);
  const day = startOfDay(seconds);
  const time = formatTime(seconds, withSeconds);
  if (day === today) {
    return time;
  }
  const label = labelDay(day, today);
  return label === 'Yesterday' ? `${time} yesterday` : `${time} on ${label}`;
}

/** How long ago it was. The date of an old save is that of its heading, so not the one in UTC. */
export function formatAge(seconds: number, now: number): string {
  return formatTimeSince(seconds, now, (day) => SHORT_DAY.format(day * 1000));
}

export function formatMoney(dollars: number): string {
  return `${dollars < 0 ? '−' : ''}$${Math.abs(dollars).toLocaleString('en-GB')}`;
}

/** A slot that is not in use can also hold a damaged save. */
export function labelSlot({ slot, difficulty, isInUse }: SaveSlot): string {
  return [`Slot ${slot}`, DIFFICULTY_LABELS[difficulty], isInUse ? '' : 'No readable save now']
    .filter(Boolean)
    .join(' · ');
}

/** The difficulty, if it is not what the slot has now: another career was played in it then. */
export function describeOtherDifficulty(copy: SaveCopy, slot: SaveSlot | null): string {
  return slot && copy.isReadable && copy.difficulty !== slot.difficulty
    ? DIFFICULTY_LABELS[copy.difficulty] || 'Normal difficulty'
    : '';
}

export function describeCopy(copy: SaveCopy): string {
  return copy.isReadable
    ? `${decodeHtmlEntities(copy.map)}, rank ${copy.rank}, ${formatMoney(copy.money)}`
    : 'No readable save';
}

/** What was achieved since the save before it, or empty if that is unknown. */
export function describeProgress({ moneyChange, distanceChange }: SaveCopy): string {
  const parts = [
    moneyChange ? (moneyChange > 0 ? '+' : '') + formatMoney(moneyChange) : '',
    distanceChange && distanceChange > 0 ? `${formatDistance(distanceChange)} driven` : '',
  ].filter(Boolean);
  if (parts.length) {
    return parts.join(', ');
  }
  return moneyChange === null || distanceChange === null
    ? ''
    : 'Nothing earned or driven since the save before';
}

/** Empty if there is nothing special about it. */
export function describeReason(reason: SaveReason): string {
  return REASON_LABELS[reason];
}

export function describeModChange({ added, removed, updated }: SaveModChange): string {
  const say = (names: string[], verb: string) =>
    names.map((name) => `${decodeHtmlEntities(name)} ${verb}`);
  return [...say(added, 'added'), ...say(removed, 'removed'), ...say(updated, 'updated')].join(
    ', ',
  );
}

export function suggestName(copy: SaveCopy | undefined, slot: number): string {
  if (!copy) {
    return `Slot ${slot}`;
  }
  const place = copy.isReadable && copy.map ? decodeHtmlEntities(copy.map) : `Slot ${slot}`;
  const moment = `, ${SHORT_DAY.format(copy.madeAt * 1000)}, ${formatTime(copy.madeAt)}`;
  return place.slice(0, MAX_NAME_LENGTH - moment.length) + moment;
}

/**
 * Lists the newest copies of one slot, up to `limit`. They come in the order in which they were
 * stored, but a save that was found, for example from another PC, can be older than those before it.
 */
export function groupByDay(stored: SaveCopy[], today: number, limit = Infinity): SaveDay[] {
  const copies = [...stored].sort((a, b) => b.madeAt - a.madeAt);
  const changes = placeModChanges(copies);
  const days: SaveDay[] = [];
  for (const [index, copy] of copies.slice(0, limit).entries()) {
    const start = startOfDay(copy.madeAt);
    let day = days.at(-1);
    if (day?.start !== start) {
      day = { start, label: labelDay(start, today), entries: [] };
      days.push(day);
    }
    day.entries.push({
      copy,
      needsSeconds: sharesMinute(copy, copies),
      modChanges: changes.get(index) ?? [],
    });
  }
  return days;
}

/**
 * Finds the place for each change of mods, so that the save below it is the last one from before
 * the change. A save that counts follows the next older one that counts, not one that was undone.
 */
function placeModChanges(copies: SaveCopy[]): Map<number, string[]> {
  const changes = new Map<number, string[]>();
  for (const [index, { modChange, isUndone }] of copies.entries()) {
    if (!modChange) {
      continue;
    }
    const before = copies.findIndex((copy, i) => i > index && (isUndone || !copy.isUndone));
    const place = before < 0 ? index : before - 1;
    const text = describeModChange(modChange);
    const others = changes.get(place) ?? [];
    if (text && !others.includes(text)) {
      changes.set(place, [...others, text]);
    }
  }
  return changes;
}

function labelDay(day: number, today: number): string {
  const yesterday = new Date(today * 1000);
  yesterday.setDate(yesterday.getDate() - 1);
  if (day === today) {
    return 'Today';
  }
  if (day === yesterday.getTime() / 1000) {
    return 'Yesterday';
  }
  const isThisYear = new Date(day * 1000).getFullYear() === yesterday.getFullYear();
  return (isThisYear ? DAY : DAY_WITH_YEAR).format(day * 1000);
}

function formatDistance(metres: number): string {
  const kilometres = metres / 1000;
  if (kilometres < 0.1) {
    return 'under 0.1 km';
  }
  const maximumFractionDigits = kilometres < 10 ? 1 : 0;
  return `${kilometres.toLocaleString('en-GB', { maximumFractionDigits })} km`;
}
