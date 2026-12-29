import { describe, expect, it } from 'vitest';
import { createTestCopy, createTestSaves, epicSaves, localTime } from './backend.test-saves';
import type { SaveCopy, SaveList } from './backend.types';
import {
  askGivingUp,
  askGoingBack,
  describeBlocked,
  describeGoingBack,
} from './going-back-question';

const now = localTime(28, 16, 50);
const target = createTestCopy('target');
const newest = (patch: Partial<SaveCopy> = {}) =>
  createTestCopy('now', { madeAt: localTime(28, 16, 47), isInFolder: true, ...patch });

const ask = (copy: SaveCopy, others: SaveCopy[] = [newest()], patch: Partial<SaveList> = {}) =>
  askGoingBack(copy, createTestSaves([...others, copy], patch), now, false);

describe('the question before going back', () => {
  it('says which save, what is undone, and that it is kept', () => {
    const { title, message } = ask(target);
    expect(title).toBe('Go back to 16:44?');
    expect(message).toContain('Slot 2 goes back to 16:44 (Black River, rank 1, $2,750).');
    expect(message).toContain('The last 3 minutes are undone. They are kept as a copy');
    expect(message).not.toContain('Quit the game');
  });

  it.each([
    [localTime(28, 16, 44) + 20, 'The last moments are undone. They are kept'],
    [localTime(28, 16, 45), 'The last minute is undone. It is kept'],
    [localTime(28, 18, 14), 'The last 90 minutes are undone.'],
    [localTime(28, 21, 50), 'The last 5 hours are undone.'],
    [localTime(30, 9, 0), 'Everything you played since then is undone. It is kept'],
  ])('measures the play that is undone (%i)', (madeAt, expected) => {
    expect(ask(target, [newest({ madeAt })]).message).toContain(expected);
  });

  it('compares with the save in the folder, not with a newer one that was undone', () => {
    const undone = createTestCopy('undone', { madeAt: localTime(28, 17, 30), isUndone: true });
    expect(ask(target, [undone, newest()]).message).toContain('The last 3 minutes');
    // Going forward again undoes no time, but still replaces what is there.
    expect(ask(undone).message).toContain('What is in the game’s folder now is kept as a copy');
  });

  it('gives no amount if the slot holds something that was not copied', () => {
    const other = createTestCopy('other', { slot: 1, isInFolder: true });
    const { message } = ask(target, [other, newest({ isInFolder: false })]);
    expect(message).toContain('Everything you played since then is undone. It is kept as a copy');
    expect(message).not.toContain('The last');
  });

  it('does not speak of undone play if the slot is empty or damaged now', () => {
    const slots = [{ slot: 2, isInUse: false, difficulty: 'normal' }] as const;
    const { message } = ask(target, [newest({ isInFolder: false })], { slots: [...slots] });
    expect(message).toContain('The slot has no readable save now.');
    expect(message).not.toContain('undone');
  });

  it('shows the seconds if another save is from the same minute', () => {
    const twin = newest({ madeAt: target.madeAt + 30 });
    expect(ask(target, [twin]).title).toBe('Go back to 16:44:00?');
  });

  it('warns about mods that are off and mods that are new', () => {
    const { message } = ask(
      createTestCopy('target', {
        modsOffNow: ['Old Crane', 'Big &amp; Tall'],
        modsNewNow: ['Better Truck'],
      }),
    );
    expect(message).toContain(
      'This save used Old Crane and Big & Tall, which are off. Their trucks can disappear.',
    );
    expect(message).toContain(
      'Better Truck was added or updated after this save and is still active. If it broke your save, switch it off before you start again.',
    );
    expect(ask(target).message).not.toMatch(/which (is|are) off|still active/);
  });

  it('says when nothing is known about the mods, or the slot had no save', () => {
    expect(ask(createTestCopy('t', { areModsKnown: false })).message).toContain(
      'SnowMan does not know which mods',
    );
    expect(ask(createTestCopy('t', { isReadable: false })).message).toContain(
      'There was no readable save in the slot then.',
    );
  });

  it('asks to quit only while the game runs', () => {
    expect(ask(target, [newest()], { isRunning: true }).message).toContain(
      'Quit the game now, in any way you like.',
    );
  });

  it('says which files are right, for a store with a cloud', () => {
    expect(ask(target).message).toMatch(/If Steam asks .* the files on this PC/);
    const list = { folders: [epicSaves], folderId: epicSaves.id };
    expect(ask(target, [newest()], list).message).toMatch(/If Epic asks/);
    const other = { id: 'x', name: 'Other', phrase: 'the game in D:\\Copy' };
    expect(ask(target, [newest()], { folders: [other], folderId: 'x' }).message).not.toContain(
      'cloud files',
    );
  });

  it('names the game if there are several', () => {
    const list = createTestSaves([newest(), target]);
    expect(askGoingBack(target, list, now, true).message).toContain(
      'Slot 2 of the Steam game goes back',
    );
  });
});

describe('while it goes back', () => {
  const goingBack = {
    phase: 'waitingForGame',
    copyId: 'target',
    slot: 2,
    madeAt: localTime(28, 16, 44),
    map: 'Black River',
    message: '',
    canCancel: true,
  } as const;

  it('says what is happening and why nothing else can be chosen', () => {
    expect(describeGoingBack(goingBack, now)).toBe('Slot 2 goes back to 16:44');
    expect(describeBlocked(goingBack, now)).toContain('cancel it in the sidebar');
    expect(describeBlocked({ ...goingBack, canCancel: false }, now)).not.toContain('cancel');
    const recovering = { ...goingBack, phase: 'recovering', canCancel: false } as const;
    expect(describeGoingBack(recovering, now)).toBe('Repairing slot 2');
    expect(describeBlocked(recovering, now)).toContain('repairing slot 2');
    expect(describeBlocked(recovering, now)).toContain('“Leave it as it is…” in the sidebar');
    const unknown = { ...recovering, slot: 0 };
    expect(describeGoingBack(unknown, now)).toBe('Repairing a save');
    expect(describeBlocked(unknown, now)).toContain('SnowMan is repairing a save.');
  });

  it('warns before it leaves a slot half changed', () => {
    const question = askGivingUp(2);
    expect(question.title).toBe('Leave slot 2 as it is?');
    expect(question.message).toContain('may hold parts of two saves');
    expect(question.message).toContain('go back to a good save');
    expect(question.isDangerous).toBe(true);
    expect(askGivingUp(0).title).toBe('Leave the save as it is?');
  });
});
