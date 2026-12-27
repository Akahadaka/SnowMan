import { ChangeDetectionStrategy, Component, inject, output, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { DetectedGame, StoreId } from './backend.types';
import { IconComponent } from './icon.component';

const STORE_NAMES: Record<StoreId, string> = {
  steam: 'Steam',
  epic: 'Epic Games Store',
  other: 'Other store',
};

/** Searches for SnowRunner and lets the user pick one of the finds. */
@Component({
  selector: 'app-game-finder',
  imports: [IconComponent],
  template: `
    <div aria-live="polite">
      @if (store.isPending('detect_games')) {
        <p class="mt-3 flex items-center gap-2 text-sm">
          <span class="loading loading-spinner loading-sm text-primary" aria-hidden="true"></span>
          Looking for SnowRunner in your Steam and Epic libraries…
        </p>
      } @else if (games(); as found) {
        <ul class="mt-3 grid gap-2">
          @for (game of found; track game.installPath) {
            <li class="flex items-center gap-4 rounded-lg border border-base-300 bg-base-100 p-3">
              <div class="min-w-0 flex-1">
                <p class="font-semibold">SnowRunner on {{ storeNames[game.store] }}</p>
                <p class="break-all text-xs text-base-content/70">{{ game.installPath }}</p>
              </div>
              <button
                type="button"
                class="btn btn-primary btn-sm"
                [attr.aria-label]="'Use ' + game.installPath"
                [disabled]="store.isPending('update_settings')"
                (click)="use(game)"
              >
                Use this
              </button>
            </li>
          } @empty {
            <li class="flex items-start gap-2 text-sm">
              <app-icon class="mt-0.5 text-warning" name="alert" />
              No SnowRunner installation was found. Choose its folder yourself.
            </li>
          }
        </ul>
      }
    </div>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GameFinderComponent {
  readonly applied = output<void>();

  protected readonly store = inject(AppStateStore);
  protected readonly storeNames = STORE_NAMES;
  protected readonly games = signal<DetectedGame[] | null>(null);

  async find(): Promise<void> {
    this.games.set(await this.store.detectGames());
  }

  protected async use(game: DetectedGame): Promise<void> {
    if (await this.store.updateSettings({ ...game })) {
      this.games.set(null);
      this.applied.emit();
    }
  }
}
