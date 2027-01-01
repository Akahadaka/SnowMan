import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { AppStateStore } from './app-state.store';

/** The switch for crash reports, and all that they hold. Works during a session as well. */
@Component({
  selector: 'app-crash-report-panel',
  templateUrl: './crash-report-panel.component.html',
  host: { class: 'grid grid-cols-[minmax(0,1fr)] gap-4' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CrashReportPanelComponent {
  protected readonly store = inject(AppStateStore);
  protected readonly crashReports = computed(() => this.store.state()?.crashReports);

  /** The switch follows the store, so a refused change never leaves it showing the wrong state. */
  protected async toggle(checkbox: HTMLInputElement): Promise<void> {
    const isOn = checkbox.checked;
    checkbox.checked = !isOn;
    await this.store.setCrashReports(isOn);
  }
}
