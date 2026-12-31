import { ChangeDetectionStrategy, Component, OnInit, computed, inject } from '@angular/core';
import { AppStateStore } from './app-state.store';
import { IconComponent } from './icon.component';
import { NotificationStore } from './notification.store';
import { NEVER_SENT, SENT_WITH_EACH_EVENT, USAGE_EVENTS } from './usage-data-list';

/** The switch for usage data, all that is sent, and the id. Works during a session as well. */
@Component({
  selector: 'app-usage-data-panel',
  imports: [IconComponent],
  templateUrl: './usage-data-panel.component.html',
  host: { class: 'grid grid-cols-[minmax(0,1fr)] gap-4' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class UsageDataPanelComponent implements OnInit {
  protected readonly store = inject(AppStateStore);
  private readonly notifications = inject(NotificationStore);

  protected readonly usage = computed(() => this.store.state()?.usage);
  protected readonly events = USAGE_EVENTS;
  protected readonly sentWithEachEvent = SENT_WITH_EACH_EVENT;
  protected readonly neverSent = NEVER_SENT;

  ngOnInit(): void {
    // The backend makes the id right before the first request, without an event about it.
    void this.store.refresh();
  }

  /** The switch follows the store, so a refused change never leaves it showing the wrong state. */
  protected async toggle(checkbox: HTMLInputElement): Promise<void> {
    const isOn = checkbox.checked;
    checkbox.checked = !isOn;
    await this.store.setUsageData(isOn);
  }

  protected async copy(field: HTMLInputElement): Promise<void> {
    try {
      await navigator.clipboard.writeText(field.value);
      this.notifications.success('The id is on your clipboard.');
    } catch {
      field.focus();
      this.notifications.error('The clipboard is not available. Copy the selected id yourself.');
    }
  }
}
