import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  afterRenderEffect,
  inject,
  viewChild,
} from '@angular/core';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { IconComponent, type IconName } from './icon.component';
import { NotificationStore, type NotificationKind } from './notification.store';

const ICONS: Record<NotificationKind, IconName> = {
  info: 'info',
  success: 'check',
  error: 'alert',
};

@Component({
  selector: 'app-notification-list',
  imports: [DecodeEntitiesPipe, IconComponent],
  template: `
    <div
      #list
      popover="manual"
      class="pointer-events-none inset-auto bottom-4 right-4 w-96 max-w-[calc(100vw-2rem)] space-y-2 overflow-visible bg-transparent text-base-content"
      [style.bottom]="aboveUsageNotice"
      aria-live="polite"
    >
      @for (entry of store.notifications(); track entry.id) {
        <div
          class="pointer-events-auto flex items-start gap-3 rounded-lg border border-l-4 border-base-300 bg-base-100 p-3 text-sm shadow-lg"
          [class.border-l-error]="entry.kind === 'error'"
          [class.border-l-success]="entry.kind === 'success'"
          [class.border-l-info]="entry.kind === 'info'"
          [attr.role]="entry.kind === 'error' ? 'alert' : null"
        >
          <app-icon
            class="mt-0.5"
            [class.text-error]="entry.kind === 'error'"
            [class.text-success]="entry.kind === 'success'"
            [class.text-info]="entry.kind === 'info'"
            [name]="icons[entry.kind]"
          />
          <p class="max-h-40 min-w-0 flex-1 overflow-y-auto whitespace-pre-line break-words">
            {{ entry.message | decodeEntities }}
          </p>
          <button
            type="button"
            class="btn btn-square btn-ghost btn-xs"
            aria-label="Dismiss"
            (click)="store.dismiss(entry.id)"
          >
            <app-icon name="close" />
          </button>
        </div>
      }
    </div>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class NotificationListComponent {
  protected readonly store = inject(NotificationStore);
  protected readonly icons = ICONS;
  /** The buttons of the notice stay free. Without it, this is the same as `bottom-4`. */
  protected readonly aboveUsageNotice = 'calc(anchor(--usage-notice top, 0px) + 1rem)';
  private readonly list = viewChild.required<ElementRef<HTMLElement>>('list');

  constructor() {
    // Showing the popover again lifts it above a modal dialog that opened in the meantime.
    afterRenderEffect(() => {
      const hasEntries = this.store.notifications().length > 0;
      const element = this.list().nativeElement;
      element.hidePopover();
      if (hasEntries) {
        element.showPopover();
      }
    });
  }
}
