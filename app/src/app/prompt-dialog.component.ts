import { ChangeDetectionStrategy, Component, inject } from '@angular/core';
import { ModalDialogComponent } from './modal-dialog.component';
import { ALTERNATIVE, PromptDialogService, type PromptRequest } from './prompt-dialog.service';

const INPUT_NAME = 'answer';

@Component({
  selector: 'app-prompt-dialog',
  imports: [ModalDialogComponent],
  template: `
    @if (prompts.request(); as request) {
      <app-modal-dialog [title]="request.title" (closed)="request.answer(null)">
        <form id="prompt-form" (submit)="submit($event, request)">
          @if (request.message) {
            <p class="whitespace-pre-line break-words">{{ request.message }}</p>
          }
          @if (request.input; as input) {
            <label class="form-control mt-1">
              <span class="label label-text">{{ input.label }}</span>
              <input
                type="text"
                class="input input-bordered w-full"
                maxlength="60"
                autofocus
                required
                [name]="inputName"
                [value]="input.value"
              />
            </label>
          }
        </form>
        <ng-container dialogActions>
          <button type="button" class="btn btn-ghost btn-sm" (click)="request.answer(null)">
            Cancel
          </button>
          @if (request.alternativeLabel; as label) {
            <button type="button" class="btn btn-sm" (click)="request.answer(alternative)">
              {{ label }}
            </button>
          }
          <button
            type="submit"
            form="prompt-form"
            class="btn btn-sm"
            [class.btn-error]="request.isDangerous"
            [class.btn-primary]="!request.isDangerous"
          >
            {{ request.confirmLabel }}
          </button>
        </ng-container>
      </app-modal-dialog>
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PromptDialogComponent {
  protected readonly prompts = inject(PromptDialogService);
  protected readonly inputName = INPUT_NAME;
  protected readonly alternative = ALTERNATIVE;

  protected submit(event: Event, request: PromptRequest): void {
    event.preventDefault();
    const answer = new FormData(event.target as HTMLFormElement).get(INPUT_NAME);
    const text = String(answer ?? '').trim();
    if (!request.input || text) {
      request.answer(text);
    }
  }
}
