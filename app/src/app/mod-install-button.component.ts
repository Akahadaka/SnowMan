import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { AppStateStore, modioKey } from './app-state.store';
import type { CatalogMod } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { describeTask, progressPercent } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { IconComponent } from './icon.component';

/** Installs or updates a mod.io mod and shows how that is going. */
@Component({
  selector: 'app-mod-install-button',
  imports: [DecodeEntitiesPipe, IconComponent],
  template: `
    @if (isBusy()) {
      <div class="grid gap-1" role="status">
        <span class="text-xs">{{ progressText() }}</span>
        <progress
          class="progress progress-primary h-1.5 w-full"
          max="100"
          [attr.value]="percent()"
          [attr.aria-label]="'Installing ' + (mod().name | decodeEntities)"
        ></progress>
      </div>
    } @else if (installed() && !hasUpdate()) {
      <span class="inline-flex h-8 items-center gap-1.5 text-sm font-semibold">
        @if (installed()?.pinned) {
          <app-icon class="text-primary" name="pin" /> {{ pinnedText() }}
        } @else {
          <app-icon class="text-success" name="check" /> Installed
        }
      </span>
    } @else {
      @if (failure(); as problem) {
        <p class="mb-1 line-clamp-2 text-xs text-error" [title]="problem">{{ problem }}</p>
      }
      <button
        type="button"
        class="btn btn-primary btn-sm"
        [disabled]="store.isLocked() || !mod().installable"
        [attr.aria-label]="label() + ' ' + (mod().name | decodeEntities)"
        (click)="store.installMod(mod().modioId)"
      >
        @if (mod().installable) {
          <app-icon [name]="hasUpdate() ? 'refresh' : 'download'" />
        }
        {{ label() }}
      </button>
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ModInstallButtonComponent {
  readonly mod = input.required<CatalogMod>();

  protected readonly store = inject(AppStateStore);
  private readonly key = computed(() => modioKey(this.mod().modioId));
  private readonly task = computed(() => this.store.tasks().get(this.key()));

  protected readonly installed = computed(() =>
    this.store.installedByModioId().get(this.mod().modioId),
  );
  protected readonly hasUpdate = computed(() => !!this.installed()?.canUpdate);
  protected readonly pinnedText = computed(() => {
    const version = this.installed()?.mod.version;
    return version ? `Pinned at ${decodeHtmlEntities(version)}` : 'Pinned';
  });
  protected readonly isBusy = computed(() => this.store.isPending(this.key()));
  protected readonly progressText = computed(() => {
    const task = this.task();
    return task ? describeTask(task) : 'Starting…';
  });
  /** `null` leaves the attribute out, which shows an indeterminate bar. */
  protected readonly percent = computed(() => {
    const task = this.task();
    return task?.phase === 'downloading' ? progressPercent(task) : null;
  });
  protected readonly failure = computed(() => {
    const task = this.task();
    return task?.phase === 'failed' ? describeTask(task) : '';
  });
  protected readonly label = computed(() => {
    if (!this.mod().installable) {
      return 'Not installable';
    }
    if (this.hasUpdate()) {
      return 'Update';
    }
    return this.failure() ? 'Try again' : 'Install';
  });
}
