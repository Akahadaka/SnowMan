import {
  ChangeDetectionStrategy,
  Component,
  OnInit,
  inject,
  output,
  viewChild,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import { DIALOGS } from './dialog.bridge';
import { GameFinderComponent } from './game-finder.component';
import { IconComponent } from './icon.component';
import { guessStore } from './store-guess';

/** Shown on the first run, when SnowMan does not know where the game is. */
@Component({
  selector: 'app-game-setup-page',
  imports: [GameFinderComponent, IconComponent],
  template: `
    <main class="h-full overflow-y-auto bg-base-200">
      <div class="mx-auto grid min-h-full max-w-2xl content-center gap-6 px-6 py-10">
        <header class="flex items-center gap-4">
          <img src="assets/snowman-logo.svg" alt="" class="size-14" />
          <div>
            <h1 class="text-2xl font-bold">Welcome to SnowMan</h1>
            <p class="text-base-content/80">
              Choose your SnowRunner installation. SnowMan only changes it while you play with mods.
            </p>
          </div>
        </header>

        <app-game-finder (applied)="finishIfReady()" />

        @if (store.state(); as state) {
          @if (state.settings.installPath && !state.gameReady) {
            <p class="flex items-start gap-2 text-sm" role="alert">
              <app-icon class="mt-0.5 text-error" name="alert" />
              {{ state.gameProblem || 'That folder does not hold a working SnowRunner.' }}
            </p>
          }
        }

        <div class="flex flex-wrap gap-2">
          <button type="button" class="btn btn-outline btn-sm" (click)="browse()">
            <app-icon name="folder" /> Choose the folder…
          </button>
          <button
            type="button"
            class="btn btn-ghost btn-sm"
            [disabled]="store.isPending('detect_games')"
            (click)="finder().find()"
          >
            <app-icon name="refresh" /> Search again
          </button>
          <button type="button" class="btn btn-ghost btn-sm ml-auto" (click)="finished.emit()">
            Skip for now
          </button>
        </div>
      </div>
    </main>
  `,
  host: { class: 'block h-full' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GameSetupPageComponent implements OnInit {
  readonly finished = output<void>();

  protected readonly store = inject(AppStateStore);
  protected readonly finder = viewChild.required(GameFinderComponent);
  private readonly dialogs = inject(DIALOGS);

  ngOnInit(): void {
    queueMicrotask(() => void this.finder().find());
  }

  protected async browse(): Promise<void> {
    const installPath = await this.dialogs.pickFolder('Choose the SnowRunner folder');
    if (installPath) {
      await this.store.updateSettings({ installPath, store: guessStore(installPath) });
      this.finishIfReady();
    }
  }

  protected finishIfReady(): void {
    if (this.store.state()?.gameReady) {
      this.finished.emit();
    }
  }
}
