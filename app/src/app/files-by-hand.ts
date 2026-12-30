import type { FileByHand, ImportResult, SharedModPreview } from './backend.types';
import { listNames, pluralise } from './display-format';

const NEEDS_PAGE = 'when you import it, or SnowMan cannot recognise it.';

/** Whether SnowMan can tell that an imported file is the shared one. */
export function isRecognisable({ page, hasChecksum }: { page: string; hasChecksum: boolean }) {
  return !!page || hasChecksum;
}

/** What the player can do about a mod that has to be fetched by hand. */
export function describeMissingFile(file: FileByHand): string {
  const { page, hasChecksum, here } = file;
  if (!isRecognisable(file)) {
    return 'Ask the other player for the file and import it into this profile. SnowMan cannot recognise it, so set its place and options yourself.';
  }
  if (!page) {
    return 'Ask the other player for the file.';
  }
  const sentences: string[] = [];
  if (here.length) {
    const advice =
      here.length > 1
        ? 'If it is one of them, add that one to the profile yourself.'
        : 'If that is it, add it to the profile yourself.';
    sentences.push(`You have ${listNames(here)} from the same page. ${advice}`);
  }
  if (!hasChecksum) {
    sentences.push(`Enter its page ${NEEDS_PAGE}`);
  }
  return sentences.join(' ');
}

/** Why a mod that is used may still be another one than the shared one. */
export function describeOtherFile({ name, here }: FileByHand): string {
  return `The profile uses your ${listNames(here)} for ${listNames([name])}. Both come from the same page, but they may be different files or versions. Compare them.`;
}

/**
 * What to do before a shared profile is imported, so that all of its mods are there. An imported file
 * also goes to the profile that is open. That is right if `isForOpenProfile`.
 */
export function describePreparation(
  mods: readonly SharedModPreview[],
  isForOpenProfile = false,
): string[] {
  const missing = mods.filter((mod) => mod.status === 'byHand');
  if (!missing.length) {
    return [];
  }
  const lines: string[] = [];
  const first = missing.filter(isRecognisable);
  if (first.length) {
    const have = first.length > 1 ? 'have' : 'has';
    const [them, They] = first.length > 1 ? ['them', 'They are'] : ['it', 'It is'];
    lines.push(
      `${pluralise(first.length, 'mod')} ${have} to be fetched by hand. For the same order and options, get ${them} first with “Import file” on the Installed page, then come back to this code.${
        isForOpenProfile
          ? ''
          : ` ${They} also added to the profile that is open now; take ${them} out of it afterwards.`
      }`,
    );
  }
  if (first.some((mod) => !mod.page)) {
    lines.push('Ask the other player for the files of mods that have no link.');
  }
  const needPage = first.filter((mod) => !mod.hasChecksum).map((mod) => mod.name);
  if (needPage.length) {
    lines.push(`Enter the page of ${listNames(needPage)} ${NEEDS_PAGE}`);
  }
  const unknown = missing.filter((mod) => !isRecognisable(mod)).map((mod) => mod.name);
  if (unknown.length) {
    const [file, them, place] =
      unknown.length > 1 ? ['files', 'them', 'their places'] : ['file', 'it', 'its place'];
    lines.push(
      `Import ${listNames(unknown)} after this profile, with the ${file} from the other player. SnowMan cannot recognise ${them}, so set ${place} and options yourself.`,
    );
  }
  return lines;
}

export function summariseImport(result: ImportResult): string {
  const { installed, leftOff, failed, toFetch, toCompare, removed } = result;
  const succeeded = installed.length + leftOff.length;
  if (!succeeded && !failed.length && !toFetch.length && !removed.length) {
    if (toCompare.length) {
      return `No mods had to be changed, but ${toCompare.length} may be another file than the shared one.`;
    }
    return result.notes.length ? 'No mods had to be changed.' : 'There was nothing to do.';
  }
  const parts = [`${pluralise(succeeded, 'mod')} succeeded`];
  if (failed.length) {
    parts.push(`${failed.length} failed`);
  }
  if (removed.length) {
    parts.push(`${removed.length} taken out`);
  }
  if (toFetch.length) {
    parts.push(`${toFetch.length} ${toFetch.length > 1 ? 'are' : 'is'} left to fetch by hand`);
  }
  return `${parts.join(', ')}.`;
}
