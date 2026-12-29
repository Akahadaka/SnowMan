import {
  ChangeDetectionStrategy,
  Component,
  Injector,
  OnInit,
  computed,
  inject,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import { rescueFocusOnChange } from './focus-rescue';
import { askGivingUp, describeGoingBack } from './going-back-question';
import { IconComponent } from './icon.component';
import { PromptDialogService } from './prompt-dialog.service';
import { SavesStore } from './saves.store';

/** Says on every page that SnowMan is going back to a save, and afterwards how that ended. */
@Component({
  selector: 'app-going-back-panel',
  imports: [IconComponent],
  template: `
    @if (saves.goingBack(); as goingBack) {
      <section
        class="grid grid-cols-[minmax(0,1fr)] gap-2 rounded-lg border border-primary bg-base-100 p-3"
        role="status"
        aria-label="Going back to a save"
      >
        <p class="flex items-center gap-2 text-sm font-semibold">
          <span
            class="loading loading-spinner loading-xs shrink-0 text-primary"
            aria-hidden="true"
          ></span>
          <span class="min-w-0 break-words">{{ title() }}</span>
        </p>
        <p class="break-words text-xs">{{ goingBack.message }}</p>
        @if (goingBack.canCancel) {
          <button
            type="button"
            class="btn btn-outline btn-sm"
            aria-label="Cancel going back"
            (click)="saves.cancelGoingBack()"
          >
            Cancel
          </button>
        }
        @if (goingBack.phase === 'recovering') {
          <button type="button" class="btn btn-outline btn-sm" (click)="giveUp(goingBack.slot)">
            Leave it as it is…
          </button>
        }
      </section>
    } @else if (saves.notice(); as notice) {
      <section
        class="grid grid-cols-[minmax(0,1fr)] gap-2 rounded-lg border bg-base-100 p-3"
        aria-label="Going back to a save"
        [class.border-primary]="!notice.isError"
        [class.border-error]="notice.isError"
        [attr.role]="notice.isError ? 'alert' : 'status'"
      >
        <div class="flex items-start gap-2">
          <app-icon
            class="mt-0.5"
            [class.text-success]="!notice.isError"
            [class.text-error]="notice.isError"
            [name]="notice.isError ? 'alert' : 'check'"
          />
          <p class="min-w-0 flex-1 break-words text-sm">{{ notice.message }}</p>
          <button
            type="button"
            class="btn btn-square btn-ghost btn-xs"
            aria-label="Dismiss the message about going back"
            (click)="saves.dismissNotice()"
          >
            <app-icon name="close" />
          </button>
        </div>
        @if (!notice.isError) {
          <p class="break-words text-xs">
            If the save is still broken, go back to the next older one.
          </p>
          <p class="break-words text-xs">
            Keep SnowMan open when you start the game. Otherwise a map can show its newer state.
          </p>
        }
        @if (notice.canStart) {
          <button
            type="button"
            class="btn btn-primary btn-sm"
            [disabled]="!readiness()?.canStartModded || isLaunching()"
            (click)="app.launch(true)"
          >
            <app-icon name="play" /> Start modded
          </button>
          <button
            type="button"
            class="btn btn-outline btn-sm"
            [disabled]="!readiness()?.canStartVanilla || isLaunching()"
            (click)="app.launch(false)"
          >
            Start vanilla
          </button>
        }
      </section>
    }
  `,
  host: { class: 'block empty:hidden' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GoingBackPanelComponent implements OnInit {
  protected readonly saves = inject(SavesStore);
  protected readonly app = inject(AppStateStore);
  private readonly prompts = inject(PromptDialogService);

  protected readonly title = computed(() => {
    const goingBack = this.saves.goingBack();
    return goingBack ? describeGoingBack(goingBack, Date.now() / 1000) : '';
  });
  protected readonly readiness = this.app.launchReadiness;
  protected readonly isLaunching = computed(() => this.app.isPending('launch_game'));

  constructor() {
    // The buttons go with the state that they are for, also without a click. The link to the open
    // page is near and always there.
    rescueFocusOnChange(
      inject(Injector),
      () => [this.saves.goingBack(), this.saves.notice()],
      () => !!document.activeElement?.closest('app-going-back-panel'),
      () => document.querySelector<HTMLElement>('nav [aria-current="page"]'),
    );
  }

  ngOnInit(): void {
    void this.saves.start();
  }

  protected async giveUp(slot: number): Promise<void> {
    if (this.saves.isPending('give_up_going_back')) {
      return;
    }
    const isConfirmed = await this.prompts.confirm(askGivingUp(slot));
    // SnowMan may have finished while the question was open.
    if (isConfirmed && this.saves.goingBack()?.phase === 'recovering') {
      await this.saves.giveUpGoingBack();
    }
  }
}
