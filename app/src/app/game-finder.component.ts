import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { Installation } from './backend.types';
import { DIALOGS } from './dialog.bridge';
import { IconComponent } from './icon.component';
import { guessStore } from './store-guess';

/** Lists the installations of SnowRunner. The player chooses one, looks for more or adds a folder. */
@Component({
  selector: 'app-game-finder',
  imports: [IconComponent],
  template: `
    <ul class="grid grid-cols-[minmax(0,1fr)] gap-2" aria-label="Installations of SnowRunner">
      @for (game of store.installations(); track game.id) {
        <li
          #row
          tabindex="-1"
          class="flex flex-wrap items-center gap-2 rounded-lg border border-base-300 bg-base-100 p-3"
        >
          <div class="min-w-0 flex-1 basis-56">
            <p class="flex flex-wrap items-center gap-2 font-semibold">
              <span class="min-w-0 break-words">{{ game.name }}</span>
              @if (game.id === activeId()) {
                <span class="badge badge-primary badge-sm">In use</span>
              }
              @if (!game.isFound) {
                <span class="badge badge-warning badge-sm">Not found</span>
              }
            </p>
            <p class="break-all text-xs text-base-content/70">{{ game.installPath }}</p>
            @if (game.id === activeId() && problem()) {
              <p class="mt-1 break-words text-sm text-error" role="alert">{{ problem() }}</p>
            }
          </div>
          @if (game.id !== activeId()) {
            <button
              type="button"
              class="btn btn-primary btn-sm"
              [attr.aria-label]="'Use this: ' + game.name"
              [disabled]="!game.isFound || isBlocked()"
              (click)="use(game, row)"
            >
              Use this
            </button>
          }
          @if (!game.isDetected || !game.isFound) {
            <button
              type="button"
              class="btn btn-ghost btn-sm"
              title="For a game that you have moved. Its settings stay."
              [attr.aria-label]="'Change folder of ' + game.name"
              [disabled]="isBlocked()"
              (click)="changeFolder(game)"
            >
              Change folder…
            </button>
            <button
              type="button"
              class="btn btn-ghost btn-sm"
              [attr.aria-label]="'Remove from the list: ' + game.name"
              [disabled]="isBlocked()"
              (click)="remove(game, addButton)"
            >
              Remove
            </button>
          }
        </li>
      } @empty {
        <li class="flex items-start gap-2 text-sm">
          <app-icon class="mt-0.5 text-warning" name="alert" />
          No SnowRunner installation was found. Choose its folder yourself.
        </li>
      }
    </ul>

    <div class="mt-3 flex flex-wrap items-center gap-2">
      <button
        type="button"
        class="btn btn-outline btn-sm"
        [disabled]="isBlocked()"
        (click)="search()"
      >
        <app-icon name="refresh" /> Search again
      </button>
      <button
        #addButton
        type="button"
        class="btn btn-outline btn-sm"
        [disabled]="isBlocked()"
        (click)="addFolder()"
      >
        <app-icon name="folder" /> Add a folder…
      </button>
      <p class="flex items-center gap-2 text-sm" role="status">
        @if (isSearching()) {
          <span class="loading loading-spinner loading-sm text-primary" aria-hidden="true"></span>
          Looking for SnowRunner in your Steam and Epic libraries…
        } @else {
          {{ note() }}
        }
      </p>
    </div>
  `,
  host: { class: 'block' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GameFinderComponent {
  protected readonly store = inject(AppStateStore);
  private readonly dialogs = inject(DIALOGS);

  protected readonly activeId = computed(() => this.store.activeInstallation()?.id ?? '');
  protected readonly isBlocked = computed(() => !!this.store.switchLock());
  protected readonly isSearching = computed(() => this.store.isPending('detect_games'));
  protected readonly problem = computed(() => {
    const state = this.store.state();
    return state && !state.gameReady
      ? state.gameProblem || 'SnowRunner was not found in this folder.'
      : '';
  });
  /** What the last search came to. */
  protected readonly note = signal('');

  protected async search(): Promise<void> {
    this.note.set('');
    const known = new Set(this.store.installations().map((game) => game.id));
    if (
      (await this.store.detectGames()) &&
      this.store.installations().every((game) => known.has(game.id))
    ) {
      this.note.set('Nothing new was found.');
    }
  }

  /** The button is gone afterwards, so the focus moves on to its row. */
  protected async use(game: Installation, row: HTMLElement): Promise<void> {
    if (await this.store.selectInstallation(game.id)) {
      row.focus();
    }
  }

  protected async remove(game: Installation, next: HTMLElement): Promise<void> {
    if (await this.store.removeInstallation(game.id)) {
      next.focus();
    }
  }

  /** The settings of a game that was moved stay, which adding its new folder would not do. */
  protected async changeFolder(game: Installation): Promise<void> {
    this.note.set('');
    const installPath = await this.dialogs.pickFolder(
      'Choose the new folder of this game',
      game.installPath,
    );
    if (installPath) {
      await this.store.changeInstallationFolder(game.id, installPath);
    }
  }

  protected async addFolder(): Promise<void> {
    this.note.set('');
    const installPath = await this.dialogs.pickFolder('Choose the SnowRunner folder');
    if (installPath) {
      await this.store.addInstallation(installPath, guessStore(installPath));
    }
  }
}
