import {
  ChangeDetectionStrategy,
  Component,
  Injector,
  computed,
  inject,
  signal,
} from '@angular/core';
import { Router } from '@angular/router';
import { AppStateStore } from './app-state.store';
import { moveFocus, rescueFocus } from './focus-rescue';
import { reportOnScreen } from './on-screen';

/** Tells the player about usage data until there is an answer. */
@Component({
  selector: 'app-usage-notice',
  template: `
    <p class="sr-only" role="status">{{ announcement() }}</p>
    @if (isDue()) {
      <section
        class="flex items-center gap-6 border-t border-base-300 bg-base-200 px-6 py-4 text-sm [anchor-name:--usage-notice]"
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
            {{ timing() }} If you do nothing, it stays on. You can change this in Settings.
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
  // Positioned, which keeps hidden text for screen readers from stretching the page.
  host: { class: 'relative block' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class UsageNoticeComponent {
  protected readonly store = inject(AppStateStore);
  private readonly router = inject(Router);
  private readonly injector = inject(Injector);

  protected readonly isDue = computed(() => !!this.store.state()?.usage?.isNoticeDue);

  /** In the run that shows this first, nothing is sent. */
  protected readonly timing = computed(() =>
    this.store.state()?.usage?.isSending
      ? 'SnowMan sends it now. Turn it off to stop.'
      : 'Nothing is sent now. SnowMan begins to send it at its next start, unless you turn it off.',
  );

  private readonly isSeen = signal(false);
  /** Screen readers only read out what changes, so this is empty at first. */
  protected readonly announcement = computed(() =>
    this.isDue() && this.isSeen()
      ? 'Usage data is on. The notice at the end of the page has the choices.'
      : '',
  );

  constructor() {
    // Sending may begin only after a run in which the player could see this.
    reportOnScreen(this.isDue, () => {
      this.isSeen.set(true);
      void this.store.reportUsageNotice();
    });
  }

  protected async answer(isWanted: boolean): Promise<void> {
    if (this.store.isPending('set_usage_data')) {
      return;
    }
    await this.store.setUsageData(isWanted);
    // Even if Turn off could not be saved, it is off now and the old id is only in Settings.
    if (!isWanted && this.store.state()?.usage?.formerId) {
      await this.router.navigateByUrl('/settings');
      moveFocus(this.injector, () => document.getElementById('usage-data'));
    } else {
      rescueFocus(this.injector, () => document.querySelector('main'));
    }
  }
}
