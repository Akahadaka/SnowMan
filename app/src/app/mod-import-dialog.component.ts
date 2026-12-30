import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  OnInit,
  computed,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import { ModImport, NEW_MOD } from './mod-import';
import { ModalDialogComponent } from './modal-dialog.component';
import { NexusPageFieldComponent } from './nexus-page-field.component';
import { NotificationStore } from './notification.store';

/** Asks what a file or folder is, and imports it. */
@Component({
  selector: 'app-mod-import-dialog',
  imports: [ModalDialogComponent, NexusPageFieldComponent],
  templateUrl: './mod-import-dialog.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ModImportDialogComponent implements OnInit {
  readonly path = input.required<string>();
  readonly closed = output<void>();

  protected readonly store = inject(AppStateStore);
  private readonly notifications = inject(NotificationStore);
  private readonly pageField = viewChild(NexusPageFieldComponent);
  private readonly choiceField = viewChild<ElementRef<HTMLSelectElement>>('choiceField');
  /** After “Continue in the background” there is nobody left to tell. */
  private isDestroyed = false;

  protected readonly newMod = NEW_MOD;
  protected readonly form = signal<ModImport | null>(null);
  protected readonly isImporting = computed(() => this.store.isPending('import_local'));

  constructor() {
    inject(DestroyRef).onDestroy(() => (this.isDestroyed = true));
  }

  async ngOnInit(): Promise<void> {
    const form = new ModImport(this.path(), this.store);
    this.form.set(form);
    await form.setPage('');
    if (!form.inspection() && !this.isDestroyed) {
      // The notification says why it failed.
      this.closed.emit();
    }
  }

  protected async submit(event: Event): Promise<void> {
    event.preventDefault();
    const form = this.form();
    if (!form || this.isImporting()) {
      return;
    }
    const outcome = await form.submit();
    if (outcome === 'done') {
      this.notifications.success('Mod imported.');
    }
    if (this.isDestroyed) {
      return;
    }
    switch (outcome) {
      case 'done':
        this.closed.emit();
        break;
      case 'needsPage':
        this.pageField()?.focus();
        break;
      case 'needsChoice':
        this.choiceField()?.nativeElement.focus();
        break;
    }
  }
}
