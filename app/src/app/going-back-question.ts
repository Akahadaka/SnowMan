import type { GoingBack, SaveCopy, SaveFolder, SaveList } from './backend.types';
import { decodeHtmlEntities } from './html-entities';
import type { ConfirmOptions } from './prompt-dialog.service';
import { describeCopy, formatMoment, sharesMinute } from './save-copies';

const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** The question before going back. Says all that the player should know first. */
export function askGoingBack(
  copy: SaveCopy,
  list: SaveList,
  now: number,
  hasSeveralGames: boolean,
): ConfirmOptions {
  const moment = formatMoment(copy.madeAt, now, sharesMinute(copy, list.copies));
  const folder = list.folders.find((candidate) => candidate.id === list.folderId);
  const game = folder && hasSeveralGames ? ` of ${folder.phrase}` : '';
  const paragraphs = [
    copy.isReadable
      ? `Slot ${copy.slot}${game} goes back to ${moment} (${describeCopy(copy)}).`
      : `Slot ${copy.slot}${game} goes back to ${moment}. There was no readable save in the slot then. The game may show it as empty or not load it.`,
    describeUndone(copy, list),
    ...describeMods(copy),
    list.isRunning
      ? 'Quit the game now, in any way you like. SnowMan waits until it has closed.'
      : '',
    describeCloud(folder),
  ];
  return {
    title: `Go back to ${moment}?`,
    message: paragraphs.filter(Boolean).join('\n\n'),
    confirmLabel: 'Go back to this save',
  };
}

export function describeGoingBack({ phase, slot, madeAt }: GoingBack, now: number): string {
  return phase === 'recovering'
    ? `Repairing ${nameRepaired(slot)}`
    : `Slot ${slot} goes back to ${formatMoment(madeAt, now)}`;
}

/** Why no other save can be chosen meanwhile. */
export function describeBlocked(goingBack: GoingBack, now: number): string {
  if (goingBack.phase === 'recovering') {
    return `SnowMan is repairing ${nameRepaired(goingBack.slot)}. You can go back to a save when that is done.`;
  }
  const way = goingBack.canCancel ? ', or cancel it in the sidebar' : '';
  return `${describeGoingBack(goingBack, now)}. To choose another save, wait until that is done${way}.`;
}

/** Why the game cannot be started meanwhile. */
export function describeLaunchBlock({ phase, slot }: GoingBack): string {
  return phase === 'recovering'
    ? `SnowMan is repairing ${nameRepaired(slot)}. Wait until that is done.`
    : 'SnowMan is going back to a save. Wait until that is done.';
}

/** The slot is 0 if SnowMan cannot tell which one it was. */
function nameRepaired(slot: number): string {
  return slot ? `slot ${slot}` : 'a save';
}

/** Compares with what the slot holds now. If that was not copied yet, its age is unknown. */
function describeUndone(copy: SaveCopy, { copies, slots }: SaveList): string {
  if (slots.some((entry) => entry.slot === copy.slot && !entry.isInUse)) {
    return 'The slot has no readable save now. SnowMan keeps a copy of it as it is, so you can change your mind.';
  }
  const current = copies.find((other) => other.slot === copy.slot && other.isInFolder);
  const elapsed = current ? current.madeAt - copy.madeAt : Infinity;
  if (elapsed <= 0) {
    return 'What is in the game’s folder now is kept as a copy, so you can change your mind.';
  }
  const { what, isPlural } = describeLoss(elapsed);
  return isPlural
    ? `${what} are undone. They are kept as a copy, so you can change your mind.`
    : `${what} is undone. It is kept as a copy, so you can change your mind.`;
}

function describeLoss(seconds: number): { what: string; isPlural: boolean } {
  if (seconds < MINUTE) {
    return { what: 'The last moments', isPlural: true };
  }
  if (seconds < 1.5 * MINUTE) {
    return { what: 'The last minute', isPlural: false };
  }
  if (seconds < 2 * HOUR) {
    return { what: `The last ${Math.round(seconds / MINUTE)} minutes`, isPlural: true };
  }
  if (seconds < DAY) {
    return { what: `The last ${Math.round(seconds / HOUR)} hours`, isPlural: true };
  }
  return { what: 'Everything you played since then', isPlural: false };
}

function describeMods({ areModsKnown, modsOffNow, modsNewNow }: SaveCopy): string[] {
  if (!areModsKnown) {
    return ['SnowMan does not know which mods this save was played with.'];
  }
  const off = join(modsOffNow);
  const added = join(modsNewNow);
  return [
    modsOffNow.length === 1 ? `This save used ${off}, which is off. Its trucks can disappear.` : '',
    modsOffNow.length > 1
      ? `This save used ${off}, which are off. Their trucks can disappear.`
      : '',
    modsNewNow.length === 1
      ? `${added} was added or updated after this save and is still active. If it broke your save, switch it off before you start again.`
      : '',
    modsNewNow.length > 1
      ? `${added} were added or updated after this save and are still active. If one of them broke your save, switch it off before you start again.`
      : '',
  ];
}

/** The names of installations begin with that of their store. */
function describeCloud(folder: SaveFolder | undefined): string {
  const store = /^(Steam|Epic)\b/.exec(folder?.name ?? '')?.[1];
  return store
    ? `If ${store} asks about cloud files at the next start, choose the files on this PC. They are the right ones.`
    : '';
}

function join(names: string[]): string {
  return new Intl.ListFormat('en-GB').format(names.map(decodeHtmlEntities));
}
