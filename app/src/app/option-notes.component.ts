import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { DecodeEntitiesPipe } from './decode-entities.pipe';

/** Longer notes stay closed, so that the choices remain in view together. */
const SHORT_NOTES = 240;

/** What the author says about one option of a mod. */
@Component({
  selector: 'app-option-notes',
  imports: [DecodeEntitiesPipe],
  template: `
    <details class="text-xs" [open]="isShort()">
      <summary class="w-fit cursor-pointer text-base-content/70">
        What the author says<span class="sr-only"> about {{ subject() | decodeEntities }}</span>
      </summary>
      <p
        class="mt-1 whitespace-pre-wrap break-words border-l-2 border-base-300 pl-3"
        [textContent]="notes()"
      ></p>
    </details>
  `,
  host: { class: 'block' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class OptionNotesComponent {
  readonly notes = input.required<string>();
  readonly subject = input.required<string>();

  protected readonly isShort = computed(() => this.notes().length <= SHORT_NOTES);
}
