import {
  ChangeDetectionStrategy,
  Component,
  DOCUMENT,
  OnInit,
  computed,
  inject,
  linkedSignal,
} from '@angular/core';
import { AppShellComponent } from './app-shell.component';
import { AppStateStore } from './app-state.store';
import { GameSetupPageComponent } from './game-setup-page.component';
import { findSetupStep, type SetupStep } from './installations';
import { NotificationListComponent } from './notification-list.component';
import { PromptDialogComponent } from './prompt-dialog.component';

@Component({
  selector: 'app-root',
  imports: [
    AppShellComponent,
    GameSetupPageComponent,
    NotificationListComponent,
    PromptDialogComponent,
  ],
  template: `
    @if (store.state()) {
      @if (needsSetup()) {
        @defer (on immediate) {
          <app-game-setup-page (skipped)="needsSetup.set(false)" />
        }
      } @else {
        <app-shell />
      }
    } @else if (store.loadError(); as problem) {
      <main class="grid h-full place-content-center gap-4 p-8 text-center">
        <h1 class="text-2xl font-bold">SnowMan could not start</h1>
        <p class="max-w-lg" role="alert">{{ problem }}</p>
        <button type="button" class="btn btn-primary mx-auto" (click)="load()">Try again</button>
      </main>
    } @else {
      <main class="grid h-full place-content-center" aria-busy="true">
        <span class="loading loading-spinner loading-lg text-primary" aria-label="Loading"></span>
      </main>
    }

    <app-notification-list />
    <app-prompt-dialog />
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AppComponent implements OnInit {
  protected readonly store = inject(AppStateStore);
  /** A signal of its own, so that only a new step reopens a page that the player skipped. */
  private readonly setupStep = computed(() => findSetupStep(this.store.state()));
  /** Once open, the page stays until the chosen game works or the player skips it. */
  protected readonly needsSetup = linkedSignal<SetupStep, boolean>({
    source: this.setupStep,
    computation: (step, previous) => step === 'choose' || (step === 'repair' && !!previous?.value),
  });
  private readonly document = inject(DOCUMENT);

  ngOnInit(): void {
    void this.load();
    this.followSystemTheme();
  }

  protected async load(): Promise<void> {
    await this.store.load();
    // The splash screen of index.html has covered the page until now.
    this.document.getElementById('splash')?.remove();
  }

  /** `system-theme.js` sets the first theme before anything is painted. */
  private followSystemTheme(): void {
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', (event) => {
      document.documentElement.setAttribute('data-theme', event.matches ? 'dark' : 'light');
    });
  }
}
