import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  output,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import { ModalDialogComponent } from './modal-dialog.component';

@Component({
  selector: 'app-profile-import-dialog',
  imports: [ModalDialogComponent],
  template: `
    <app-modal-dialog title="Import profile" (closed)="closed.emit()">
      <form
        id="profile-import-form"
        class="grid gap-3"
        (submit)="submit($event, name.value, code.value)"
      >
        <label class="form-control">
          <span class="label label-text">Name of the new profile</span>
          <input
            #name
            type="text"
            class="input input-bordered w-full"
            maxlength="60"
            autofocus
            required
          />
        </label>
        <label class="form-control">
          <span class="label label-text">Code from the other player</span>
          <textarea
            #code
            class="textarea textarea-bordered h-32 font-mono text-xs"
            spellcheck="false"
            required
          ></textarea>
        </label>
        @if (isImporting()) {
          <p class="flex items-center gap-2 text-sm" role="status">
            <span class="loading loading-spinner loading-sm text-primary" aria-hidden="true"></span>
            Downloading the profile’s mods. This can take a while.
          </p>
        }
      </form>
      <ng-container dialogActions>
        <button type="button" class="btn btn-ghost btn-sm" (click)="closed.emit()">
          {{ isImporting() ? 'Continue in the background' : 'Cancel' }}
        </button>
        <button
          type="submit"
          form="profile-import-form"
          class="btn btn-primary btn-sm"
          [disabled]="isImporting()"
        >
          Import
        </button>
      </ng-container>
    </app-modal-dialog>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ProfileImportDialogComponent {
  readonly closed = output<void>();

  private readonly store = inject(AppStateStore);
  /** After “Continue in the background” there is nobody left to tell. */
  private isDestroyed = false;
  protected readonly isImporting = computed(() => this.store.isPending('import_profile'));

  constructor() {
    inject(DestroyRef).onDestroy(() => (this.isDestroyed = true));
  }

  protected async submit(event: Event, name: string, code: string): Promise<void> {
    event.preventDefault();
    if (!name.trim() || !code.trim()) {
      return;
    }
    if ((await this.store.importProfile(code.trim(), name.trim())) && !this.isDestroyed) {
      this.closed.emit();
    }
  }
}
