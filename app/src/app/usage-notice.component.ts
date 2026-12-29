import { ChangeDetectionStrategy, Component, Injector, computed, inject } from '@angular/core';
import { Router } from '@angular/router';
import { AppStateStore } from './app-state.store';
import { moveFocus, rescueFocus } from './focus-rescue';
import { reportOnScreen } from './on-screen';

/**
 * Tells the player about usage data until there is an answer. The text is the same in every run,
 * so it has to be true both before and after something was sent.
 */
@Component({
  selector: 'app-usage-notice',
  template: `
    @if (isDue()) {
      <section
        class="flex items-center gap-6 border-t border-base-300 bg-base-200 px-6 py-4 text-sm"
        aria-labelledby="usage-notice-title"
      >
        <div class="grid min-w-0 flex-1 gap-1">
          <h2 id="usage-notice-title" class="text-base font-bold">Usage data is on</h2>
          <p>
            It shows what to improve in SnowMan: which parts of it you use, whether they work,
            whether your game is from Steam or Epic, and your country. Google Analytics gets it with
            a random id.
          </p>
          <p>
            Nothing is sent when you see this for the first time. From the next start on, SnowMan
            sends it, unless you turn it off. If you do nothing, it stays on. You can change this in
            Settings.
            <button type="button" class="link" (click)="store.openPrivacyPage()">
              Privacy page
            </button>
          </p>
        </div>
        <div class="flex shrink-0 flex-col gap-2">
          <button type="button" class="btn btn-outline btn-sm" (click)="answer(false)">
            Turn off
          </button>
          <button type="button" class="btn btn-outline btn-sm" (click)="answer(true)">
            Keep on
          </button>
        </div>
      </section>
    }
  `,
  host: { class: 'block' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class UsageNoticeComponent {
  protected readonly store = inject(AppStateStore);
  private readonly router = inject(Router);
  private readonly injector = inject(Injector);

  protected readonly isDue = computed(() => !!this.store.state()?.usage?.isNoticeDue);

  constructor() {
    // Sending may begin only after a run in which the player could see this.
    reportOnScreen(this.isDue, () => void this.store.reportUsageNotice());
  }

  protected async answer(isWanted: boolean): Promise<void> {
    if (this.store.isPending('set_usage_data')) {
      return;
    }
    await this.store.setUsageData(isWanted);
    // Even if it could not be saved, it is off now and the old id is only in Settings.
    if (!isWanted && this.store.state()?.usage?.formerId) {
      await this.router.navigateByUrl('/settings');
      moveFocus(this.injector, () => document.getElementById('usage-data'));
    } else {
      rescueFocus(this.injector, () => document.querySelector('main'));
    }
  }
}
