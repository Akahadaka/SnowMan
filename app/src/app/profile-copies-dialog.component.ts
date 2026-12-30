import {
  ChangeDetectionStrategy,
  Component,
  OnInit,
  computed,
  inject,
  output,
  signal,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { CopyReason, ProfileCopy } from './backend.types';
import { capitalise, pluralise } from './display-format';
import { IconComponent } from './icon.component';
import { ModalDialogComponent } from './modal-dialog.component';
import { suggestUnusedName } from './profile-names';
import { PromptDialogService } from './prompt-dialog.service';
import { formatMoment } from './save-copies';

const REASONS: Readonly<Record<CopyReason, string>> = {
  change: '',
  update: 'Before it was updated from a shared profile',
  delete: 'Before it was deleted',
};

/** Lists the earlier copies of all profiles, and makes a new profile from one. */
@Component({
  selector: 'app-profile-copies-dialog',
  imports: [IconComponent, ModalDialogComponent],
  template: `
    <app-modal-dialog title="Earlier copies of your profiles" (closed)="closed.emit()">
      <p class="text-sm">
        SnowMan copies a profile before it is updated from a shared one or deleted, and otherwise
        before a change, once an hour at most. Restoring one makes a new profile, so nothing is
        lost.
      </p>
      @if (copies(); as list) {
        <ul class="mt-3 divide-y divide-base-300">
          @for (copy of list; track copy.id) {
            <li class="flex flex-wrap items-center gap-x-4 gap-y-2 py-2.5">
              <div class="min-w-0 flex-1 basis-56">
                <p class="break-words font-semibold">{{ copy.name }}</p>
                <p class="text-sm text-base-content/80">{{ describe(copy) }}</p>
                @if (reasons[copy.reason]) {
                  <p class="text-xs text-base-content/80">{{ reasons[copy.reason] }}</p>
                }
              </div>
              <button
                type="button"
                class="btn btn-outline btn-sm"
                [attr.aria-label]="'Restore ' + copy.name + ', ' + describe(copy)"
                [disabled]="store.isLocked() || isRestoring()"
                (click)="restore(copy)"
              >
                <app-icon name="history" /> Restore
              </button>
            </li>
          } @empty {
            <li class="py-2.5 text-sm">
              There are none yet. The first one is made when you change a profile that is at least
              an hour old, or before you update or delete one.
            </li>
          }
        </ul>
      }
      @if (isRestoring()) {
        <p class="mt-3 flex items-center gap-2 text-sm" role="status">
          <span class="loading loading-spinner loading-sm text-primary" aria-hidden="true"></span>
          Restoring the profile. Mods that are no longer here are downloaded again.
        </p>
      } @else if (store.isLocked()) {
        <p class="mt-3 text-sm" role="status">
          You can restore one when the game session has ended.
        </p>
      }
      <button dialogActions type="button" class="btn btn-ghost btn-sm" (click)="closed.emit()">
        {{ isRestoring() ? 'Continue in the background' : 'Close' }}
      </button>
    </app-modal-dialog>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ProfileCopiesDialogComponent implements OnInit {
  readonly closed = output<void>();

  protected readonly store = inject(AppStateStore);
  private readonly prompts = inject(PromptDialogService);

  protected readonly reasons = REASONS;
  /** Null until they are loaded. */
  protected readonly copies = signal<ProfileCopy[] | null>(null);
  protected readonly isRestoring = computed(() => this.store.isPending('restore_profile'));

  async ngOnInit(): Promise<void> {
    this.copies.set(await this.store.listProfileCopies());
  }

  protected describe({ madeAt, modCount }: ProfileCopy): string {
    const moment = capitalise(formatMoment(madeAt, Date.now() / 1000));
    return `${moment}, ${pluralise(modCount, 'mod')}`;
  }

  protected async restore(copy: ProfileCopy): Promise<void> {
    const names = this.store.state()?.profiles.map((profile) => profile.name) ?? [];
    const name = await this.prompts.askText({
      title: 'Restore as a new profile',
      message: '',
      confirmLabel: 'Restore',
      inputLabel: 'Profile name',
      value: suggestUnusedName(copy.name, names),
    });
    if (name && (await this.store.restoreProfile(copy.id, name))) {
      this.closed.emit();
    }
  }
}
