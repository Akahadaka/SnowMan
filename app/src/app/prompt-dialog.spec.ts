import { describe, expect, it } from 'vitest';
import '@angular/compiler';
import { ALTERNATIVE, PromptDialogService } from './prompt-dialog.service';

describe('PromptDialogService', () => {
  const options = { title: 'T', message: '', confirmLabel: 'Yes', alternativeLabel: 'Both' };

  it.each([
    ['', 'confirm'],
    [ALTERNATIVE, 'alternative'],
    [null, null],
  ] as const)('turns the answer %j into %j', async (answer, expected) => {
    const prompts = new PromptDialogService();
    const choice = prompts.choose(options);
    prompts.request()?.answer(answer);
    expect(await choice).toBe(expected);
    expect(prompts.request()).toBeNull();
  });
});
