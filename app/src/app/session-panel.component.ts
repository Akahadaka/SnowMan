import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { AppStateStore } from './app-state.store';
import { capitalise } from './display-format';
import { describePhase } from './launch-readiness';
import { PromptDialogService } from './prompt-dialog.service';

/** Says what the open game session is doing, and offers a way out if it gets stuck. */
@Component({
  selector: 'app-session-panel',
  template: `
    <section
      class="grid grid-cols-[minmax(0,1fr)] gap-2 rounded-lg border border-primary bg-base-100 p-3"
      role="status"
      aria-label="Game session"
    >
      <p class="flex items-center gap-2 text-sm font-semibold">
        <span
          class="loading loading-xs shrink-0 text-primary"
          [class.loading-ring]="phase() === 'running'"
          [class.loading-spinner]="phase() !== 'running'"
          aria-hidden="true"
        ></span>
        <span class="min-w-0 break-words">{{ title() }}</span>
      </p>
      <p class="break-words text-xs opacity-80">{{ message() }}</p>
      @if (canRestore()) {
        <button
          type="button"
          class="btn btn-outline btn-sm"
          [disabled]="store.isPending('restore_game')"
          (click)="restore()"
        >
          Restore now
        </button>
      }
    </section>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SessionPanelComponent {
  protected readonly store = inject(AppStateStore);
  private readonly prompts = inject(PromptDialogService);

  protected readonly phase = this.store.sessionPhase;
  protected readonly title = computed(() => {
    const state = this.store.state();
    return state ? describePhase(state) : '';
  });
  protected readonly canRestore = computed(
    () => this.phase() === 'running' || this.phase() === 'starting',
  );
  protected readonly message = computed(() => {
    const session = this.store.state()?.session;
    const game = this.store.sessionGame();
    if (this.phase() === 'running') {
      const mods = session?.modded
        ? `Mods are active in ${game}. Its files are restored when you quit it.`
        : 'Playing without mods.';
      // The message says that another game runs too. Then it matters most which one has the mods.
      return `${mods} ${session?.message ?? ''}`.trim();
    }
    if (session?.message) {
      return session.message;
    }
    if (this.phase() === 'waiting') {
      return `${capitalise(game)} is back to normal. SnowMan tidies the Mods folder when the other game is closed.`;
    }
    return 'This can take a moment.';
  });

  protected async restore(): Promise<void> {
    const game = this.store.sessionGame();
    const isConfirmed = await this.prompts.confirm({
      title: `Restore the files of ${game} now?`,
      message: `SnowMan normally does this when you quit the game. Quit ${game} first: taking the mods away while it runs can crash it.`,
      confirmLabel: 'Restore now',
      isDangerous: true,
    });
    if (isConfirmed) {
      await this.store.restoreGame();
    }
  }
}
