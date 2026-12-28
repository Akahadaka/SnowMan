import { ChangeDetectionStrategy, Component, inject, output } from '@angular/core';
import { AppStateStore } from './app-state.store';
import { GameFinderComponent } from './game-finder.component';

/** Shown while no installation of the game is in use, usually on the first run. */
@Component({
  selector: 'app-game-setup-page',
  imports: [GameFinderComponent],
  template: `
    <main class="h-full overflow-y-auto bg-base-200">
      <div
        class="mx-auto grid min-h-full max-w-2xl grid-cols-[minmax(0,1fr)] content-center gap-6 px-6 py-10"
      >
        <header class="flex items-center gap-4">
          <img src="assets/snowman-logo.svg" alt="" class="size-14" />
          <div>
            <h1 class="text-2xl font-bold">Welcome to SnowMan</h1>
            <p class="text-base-content/80">
              @if (store.installations().length > 1) {
                SnowRunner is installed more than once. Choose the one to play first. You can switch
                at any time.
              } @else {
                Choose your SnowRunner installation.
              }
              SnowMan only changes it while you play with mods.
            </p>
          </div>
        </header>

        <app-game-finder />

        <button type="button" class="btn btn-ghost btn-sm ml-auto" (click)="skipped.emit()">
          Skip for now
        </button>
      </div>
    </main>
  `,
  host: { class: 'block h-full' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GameSetupPageComponent {
  readonly skipped = output<void>();

  protected readonly store = inject(AppStateStore);
}
