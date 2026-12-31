import { describe, expect, it } from 'vitest';
import type { FileByHand, ImportResult, SharedModPreview } from './backend.types';
import {
  describeMissingFile,
  describeOtherFile,
  describePreparation,
  isRecognisable,
  summariseImport,
} from './files-by-hand';

const PAGE = 'https://www.nexusmods.com/snowrunner/mods/81';
const file = (patch: Partial<FileByHand> = {}): FileByHand => ({
  name: 'Mud &amp; HUD',
  page: '',
  hasChecksum: true,
  here: [],
  ...patch,
});
const shared = (patch: Partial<SharedModPreview>): SharedModPreview => ({
  name: 'Mud &amp; HUD',
  version: '',
  pinned: false,
  enabled: true,
  status: 'byHand',
  page: '',
  hasChecksum: true,
  ...patch,
});

describe('a mod that has to be fetched by hand', () => {
  it('is only asked for if it has no page', () => {
    expect(describeMissingFile(file())).toBe('Ask the other player for the file.');
    expect(describeMissingFile(file({ page: PAGE }))).toBe('');
    expect(describeMissingFile(file({ page: PAGE, hasChecksum: false }))).toBe(
      'Enter its page when you import it, or SnowMan cannot recognise it.',
    );
  });

  it('is imported after the profile if SnowMan cannot recognise it', () => {
    expect(describeMissingFile(file({ hasChecksum: false }))).toBe(
      'Ask the other player for the file and import it into this profile. SnowMan cannot recognise it, so set its place and options yourself.',
    );
    expect(isRecognisable(file({ hasChecksum: false }))).toBe(false);
    expect(isRecognisable(file())).toBe(true);
    expect(isRecognisable(file({ page: PAGE, hasChecksum: false }))).toBe(true);
    expect(describePreparation([shared({ hasChecksum: false })])).toEqual([
      'Import “Mud & HUD” after this profile, with the file from the other player. SnowMan cannot recognise it, so set its place and options yourself.',
    ]);
  });

  it('can be one of those that are here', () => {
    expect(describeMissingFile(file({ page: PAGE, here: ['Hud 1', 'Hud 2'] }))).toBe(
      'You have “Hud 1” and “Hud 2” from the same page. If it is one of them, add that one to the profile yourself.',
    );
    expect(describeMissingFile(file({ page: PAGE, here: ['Hud 1'] }))).toBe(
      'You have “Hud 1” from the same page. If that is it, add it to the profile yourself.',
    );
  });

  it('is named beside the mod that is used for it', () => {
    expect(describeOtherFile(file({ page: PAGE, here: ['Hud 1'] }))).toBe(
      'The profile uses your “Hud 1” for “Mud & HUD”. Both come from the same page, but they may be different files or versions. Compare them.',
    );
  });
});

describe('describePreparation', () => {
  it('has nothing to say if all mods are here or can be downloaded', () => {
    expect(
      describePreparation([shared({ status: 'installed' }), shared({ status: 'download' })]),
    ).toEqual([]);
  });

  it('says how to get the order and options right', () => {
    const [first, ...others] = describePreparation([
      shared({ page: PAGE }),
      shared({ page: PAGE }),
      shared({ status: 'samePage', page: PAGE }),
    ]);
    expect(first).toBe(
      '2 mods have to be fetched by hand. For the same order and options, get them first with “Import file” on the Installed page, then come back to this code. They are also added to the profile that is open now; take them out of it afterwards.',
    );
    expect(others).toEqual([]);
  });

  it('says what is special about some of them', () => {
    const lines = describePreparation([shared({}), shared({ page: PAGE, hasChecksum: false })]);
    expect(lines.slice(1)).toEqual([
      'Ask the other player for the files of mods that have no link.',
      'Enter the page of “Mud & HUD” when you import it, or SnowMan cannot recognise it.',
    ]);
  });
});

describe('summariseImport', () => {
  const result = (patch: Partial<ImportResult> = {}): ImportResult => ({
    installed: [],
    leftOff: [],
    failed: [],
    notes: [],
    toFetch: [],
    toCompare: [],
    removed: [],
    ...patch,
  });

  it('keeps what has to be fetched apart from what failed', () => {
    expect(summariseImport(result())).toBe('There was nothing to do.');
    expect(summariseImport(result({ installed: ['A'], leftOff: ['B'] }))).toBe('2 mods succeeded.');
    expect(summariseImport(result({ failed: [{ name: 'A', error: '' }] }))).toBe(
      '0 mods succeeded, 1 failed.',
    );
    expect(summariseImport(result({ toCompare: [file()] }))).toBe(
      'No mods had to be changed, but 1 may be another file than the shared one.',
    );
    expect(summariseImport(result({ notes: ['Order'] }))).toBe('No mods had to be changed.');
    expect(summariseImport(result({ removed: ['A'] }))).toBe('0 mods succeeded, 1 taken out.');
    expect(summariseImport(result({ installed: ['A'], toFetch: [file(), file()] }))).toBe(
      '1 mod succeeded, 2 are left to fetch by hand.',
    );
    expect(summariseImport(result({ toFetch: [file()], failed: [{ name: 'A', error: '' }] }))).toBe(
      '0 mods succeeded, 1 failed, 1 is left to fetch by hand.',
    );
  });
});
