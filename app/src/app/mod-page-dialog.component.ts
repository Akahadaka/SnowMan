import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  OnInit,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { LibraryMod } from './backend.types';
import { ModalDialogComponent } from './modal-dialog.component';
import { NexusPageFieldComponent } from './nexus-page-field.component';

/** Adds, changes or removes the page of an imported mod. */
@Component({
  selector: 'app-mod-page-dialog',
  imports: [ModalDialogComponent, NexusPageFieldComponent],
  template: `
    <app-modal-dialog
      [title]="mod().page ? 'Change the page' : 'Add a page'"
      (closed)="closed.emit()"
    >
      <form id="mod-page-form" (submit)="submit($event)">
        <app-nexus-page-field
          [page]="page()"
          [error]="error()"
          [isReadOnly]="isSaving()"
          (pageChange)="typePage($event)"
        />
      </form>
      <ng-container dialogActions>
        @if (mod().page) {
          <button
            type="button"
            class="btn btn-ghost btn-sm mr-auto"
            [disabled]="isSaving()"
            (click)="save('')"
          >
            Remove page
          </button>
        }
        <button type="button" class="btn btn-ghost btn-sm" (click)="closed.emit()">Cancel</button>
        <button
          type="submit"
          form="mod-page-form"
          class="btn btn-primary btn-sm"
          [disabled]="isSaving()"
        >
          Save
        </button>
      </ng-container>
    </app-modal-dialog>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ModPageDialogComponent implements OnInit {
  readonly mod = input.required<LibraryMod>();
  readonly closed = output<void>();

  private readonly store = inject(AppStateStore);
  private readonly field = viewChild(NexusPageFieldComponent);
  private isDestroyed = false;

  protected readonly page = signal('');
  protected readonly error = signal('');
  protected readonly isSaving = signal(false);

  constructor() {
    inject(DestroyRef).onDestroy(() => (this.isDestroyed = true));
  }

  ngOnInit(): void {
    this.page.set(this.mod().page ?? '');
  }

  protected typePage(page: string): void {
    this.page.set(page);
    this.error.set('');
  }

  protected submit(event: Event): void {
    event.preventDefault();
    void this.save(this.page());
  }

  protected async save(page: string): Promise<void> {
    if (this.isSaving()) {
      return;
    }
    this.isSaving.set(true);
    const problem = await this.store.setModPage(this.mod().key, page);
    this.isSaving.set(false);
    this.error.set(problem);
    if (this.isDestroyed) {
      return;
    }
    if (problem) {
      this.field()?.focus();
    } else {
      this.closed.emit();
    }
  }
}
