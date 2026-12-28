import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  OnDestroy,
  afterNextRender,
  input,
  output,
  viewChild,
} from '@angular/core';
import { IconComponent } from './icon.component';

let nextDialogId = 1;

/**
 * A native modal dialog. Show it with `@if` and remove it when `closed` fires: the browser traps
 * focus and handles Escape, and focus returns to where it was.
 */
@Component({
  selector: 'app-modal-dialog',
  imports: [IconComponent],
  template: `
    <dialog
      #dialog
      class="modal"
      [attr.aria-labelledby]="titleId"
      (close)="closed.emit()"
      (mousedown)="closeFromBackdrop($event)"
    >
      <div
        class="modal-box flex max-h-[calc(100vh-3rem)] flex-col p-0"
        [class.max-w-4xl]="size() === 'wide'"
        [class.max-w-lg]="size() === 'normal'"
      >
        <header class="flex items-start gap-4 border-b border-base-300 px-6 py-4">
          <h2 class="min-w-0 flex-1 break-words text-lg font-bold" [id]="titleId">{{ title() }}</h2>
          <button
            type="button"
            class="btn btn-square btn-ghost btn-sm"
            aria-label="Close"
            (click)="close()"
          >
            <app-icon name="close" />
          </button>
        </header>
        <!-- Positioned, which keeps hidden text for screen readers from stretching the dialog. -->
        <div class="relative min-h-0 flex-1 overflow-y-auto px-6 py-4"><ng-content /></div>
        <footer
          class="flex flex-wrap items-center justify-end gap-2 border-t border-base-300 px-6 py-3"
        >
          <ng-content select="[dialogActions]" />
        </footer>
      </div>
    </dialog>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ModalDialogComponent implements OnDestroy {
  readonly title = input.required<string>();
  readonly size = input<'normal' | 'wide'>('normal');
  readonly closed = output<void>();

  protected readonly titleId = `dialog-title-${nextDialogId++}`;
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');
  private readonly previousFocus = document.activeElement;

  constructor() {
    afterNextRender(() => this.dialog().nativeElement.showModal());
  }

  ngOnDestroy(): void {
    if (this.previousFocus instanceof HTMLElement) {
      this.previousFocus.focus();
    }
  }

  close(): void {
    this.dialog().nativeElement.close();
  }

  protected closeFromBackdrop(event: MouseEvent): void {
    if (event.target === this.dialog().nativeElement) {
      this.close();
    }
  }
}
