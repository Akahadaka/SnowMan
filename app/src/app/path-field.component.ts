import { ChangeDetectionStrategy, Component, input, output } from '@angular/core';
import { IconComponent } from './icon.component';

let nextFieldId = 1;

/** A path that can be typed or picked. Reports a change when the user leaves the field. */
@Component({
  selector: 'app-path-field',
  imports: [IconComponent],
  template: `
    <label class="font-semibold" [for]="id">{{ label() }}</label>
    <p class="break-words text-sm text-base-content/70" [id]="id + '-hint'">{{ hint() }}</p>
    <div class="mt-1 flex gap-2">
      <input
        #field
        type="text"
        class="input input-sm input-bordered min-w-0 flex-1"
        spellcheck="false"
        [id]="id"
        [class.input-error]="!!problem()"
        [attr.aria-invalid]="!!problem()"
        [attr.aria-describedby]="id + '-hint'"
        [disabled]="disabled()"
        [value]="value()"
        (change)="changed.emit(field.value.trim())"
      />
      <button
        type="button"
        class="btn btn-outline btn-sm"
        [attr.aria-label]="'Browse for the ' + label().toLowerCase()"
        [disabled]="disabled()"
        (click)="browse.emit()"
      >
        <app-icon name="folder" /> Browse…
      </button>
    </div>
    @if (problem()) {
      <p class="mt-1 break-words text-sm text-error" role="alert">{{ problem() }}</p>
    }
  `,
  host: { class: 'block' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PathFieldComponent {
  readonly label = input.required<string>();
  readonly hint = input.required<string>();
  readonly value = input.required<string>();
  readonly problem = input('');
  readonly disabled = input(false);
  readonly changed = output<string>();
  readonly browse = output<void>();

  protected readonly id = `path-field-${nextFieldId++}`;
}
