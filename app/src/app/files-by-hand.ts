import type { FileByHand, ImportResult, SharedModPreview } from './backend.types';
import { listNames, pluralise } from './display-format';

const NEEDS_PAGE = 'when you import it, or SnowMan cannot recognise it.';

/** What the player can do about a mod that has to be fetched by hand. */
export function describeMissingFile({ page, needsPage, here }: FileByHand): string {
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
  if (needsPage) {
    sentences.push(`Enter its page ${NEEDS_PAGE}`);
  }
  return sentences.join(' ');
}

/** Why a mod that is used may still be another one than the shared one. */
export function describeOtherFile({ name, here }: FileByHand): string {
  return `The profile uses your ${listNames(here)} for ${listNames([name])}. Both come from the same page, but they may be different files or versions. Compare them.`;
}

/** What to do before a shared profile is imported, so that all of its mods are there. */
export function describePreparation(mods: readonly SharedModPreview[]): string[] {
  const missing = mods.filter((mod) => mod.status === 'byHand');
  if (!missing.length) {
    return [];
  }
  const have = missing.length > 1 ? 'have' : 'has';
  const [them, They] = missing.length > 1 ? ['them', 'They are'] : ['it', 'It is'];
  const lines = [
    `${pluralise(missing.length, 'mod')} ${have} to be fetched by hand. For the same order and options, get ${them} first with “Import file” on the Installed page, then come back to this code. ${They} also added to the profile that is open now; take ${them} out of it afterwards.`,
  ];
  if (missing.some((mod) => !mod.page)) {
    lines.push('Ask the other player for the files of mods that have no link.');
  }
  const unknown = missing.filter((mod) => mod.needsPage).map((mod) => mod.name);
  if (unknown.length) {
    lines.push(`Enter the page of ${listNames(unknown)} ${NEEDS_PAGE}`);
  }
  return lines;
}

export function summariseImport({ installed, leftOff, failed, toFetch }: ImportResult): string {
  const succeeded = installed.length + leftOff.length;
  if (!succeeded && !failed.length && !toFetch.length) {
    return 'There was nothing to do.';
  }
  const parts = [`${pluralise(succeeded, 'mod')} succeeded`];
  if (failed.length) {
    parts.push(`${failed.length} failed`);
  }
  if (toFetch.length) {
    parts.push(`${toFetch.length} ${toFetch.length > 1 ? 'are' : 'is'} left to fetch by hand`);
  }
  return `${parts.join(', ')}.`;
}
