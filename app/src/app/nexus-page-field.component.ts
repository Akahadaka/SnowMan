import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  input,
  output,
  viewChild,
} from '@angular/core';

/** The address of a mod's page on Nexus Mods. */
@Component({
  selector: 'app-nexus-page-field',
  template: `
    <label class="form-control">
      <span class="label label-text"
        >Page on Nexus Mods{{ isLaterPossible() ? ' (optional)' : '' }}</span
      >
      <input
        #field
        type="text"
        inputmode="url"
        class="input input-bordered w-full"
        placeholder="https://www.nexusmods.com/snowrunner/mods/…"
        spellcheck="false"
        autocomplete="off"
        autofocus
        aria-describedby="nexus-page-hint nexus-page-error"
        [attr.aria-invalid]="!!error()"
        [class.input-error]="!!error()"
        [readOnly]="isReadOnly()"
        [value]="page()"
        (input)="pageChange.emit(field.value)"
        (change)="checked.emit()"
      />
    </label>
    @if (isLaterPossible()) {
      <p id="nexus-page-hint" class="mt-1 text-xs text-base-content/70">
        Only if you downloaded it from Nexus Mods. You can add it later.
      </p>
    }
    <p id="nexus-page-error" class="mt-1 break-words text-sm text-error" role="alert">
      {{ error() }}
    </p>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class NexusPageFieldComponent {
  readonly page = input.required<string>();
  readonly error = input('');
  readonly isReadOnly = input(false);
  /** Says that the player need not fill it in now. */
  readonly isLaterPossible = input(false);
  readonly pageChange = output<string>();
  /** The player has finished the address. */
  readonly checked = output<void>();

  private readonly field = viewChild.required<ElementRef<HTMLInputElement>>('field');

  focus(): void {
    this.field().nativeElement.focus();
  }
}
