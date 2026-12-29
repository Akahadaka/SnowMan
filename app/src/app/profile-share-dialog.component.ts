import {
  ChangeDetectionStrategy,
  Component,
  OnInit,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { Profile } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { DIALOGS } from './dialog.bridge';
import { IconComponent } from './icon.component';
import { ModalDialogComponent } from './modal-dialog.component';
import { NotificationStore } from './notification.store';
import { profileFileName } from './profile-names';

/** Hands out a profile as a code or a file, so that a co-op group can play with the same mods. */
@Component({
  selector: 'app-profile-share-dialog',
  imports: [DecodeEntitiesPipe, IconComponent, ModalDialogComponent],
  template: `
    <app-modal-dialog [title]="'Share “' + profile().name + '”'" (closed)="closed.emit()">
      <div class="grid grid-cols-[minmax(0,1fr)] gap-3">
        <p>
          Send the code or the file to the other players. Importing it downloads the same versions
          of the same mods, in the same order and with the same options.
        </p>
        <p>
          Mods that you pinned are pinned for them too. The others change when somebody updates
          them, so pin those that have to stay the same.
        </p>
        <label class="form-control">
          <span class="label label-text">Code</span>
          <textarea
            #codeBox
            class="textarea textarea-bordered h-24 break-all font-mono text-xs"
            readonly
            [value]="code()"
            (focus)="codeBox.select()"
          ></textarea>
        </label>
        @if (linkedMods().length) {
          <div class="flex items-start gap-2 text-sm">
            <app-icon class="mt-0.5" name="external" />
            <div class="min-w-0">
              <p>Your friends get a link to these, and have to fetch them by hand:</p>
              <ul class="mt-1 list-disc pl-5">
                @for (mod of linkedMods(); track mod.key) {
                  <li class="break-words">{{ mod.name | decodeEntities }}</li>
                }
              </ul>
            </div>
          </div>
        }
        @if (unlinkedMods().length) {
          <div class="flex items-start gap-2 text-sm">
            <app-icon class="mt-0.5 text-warning" name="alert" />
            <div class="min-w-0">
              <p>These came from files on your computer, so send those files along:</p>
              <ul class="mt-1 list-disc pl-5">
                @for (mod of unlinkedMods(); track mod.key) {
                  <li class="break-words">{{ mod.name | decodeEntities }}</li>
                }
              </ul>
            </div>
          </div>
        }
      </div>
      <ng-container dialogActions>
        <button
          type="button"
          class="btn btn-outline btn-sm"
          [disabled]="!code()"
          (click)="saveFile()"
        >
          <app-icon name="download" /> Save as a file…
        </button>
        <button
          type="button"
          class="btn btn-primary btn-sm"
          [disabled]="!code()"
          (click)="copy(codeBox)"
        >
          <app-icon name="copy" /> Copy code
        </button>
      </ng-container>
    </app-modal-dialog>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ProfileShareDialogComponent implements OnInit {
  readonly profile = input.required<Profile>();
  readonly closed = output<void>();

  private readonly store = inject(AppStateStore);
  private readonly dialogs = inject(DIALOGS);
  private readonly notifications = inject(NotificationStore);

  protected readonly code = signal('');
  protected readonly linkedMods = computed(() => this.localMods().filter((mod) => !!mod.page));
  protected readonly unlinkedMods = computed(() => this.localMods().filter((mod) => !mod.page));
  private readonly localMods = computed(() => {
    const keys = new Set(this.profile().mods.map((mod) => mod.key));
    const library = this.store.state()?.library ?? [];
    return library.filter((mod) => keys.has(mod.key) && mod.modioId <= 0);
  });

  async ngOnInit(): Promise<void> {
    this.code.set((await this.store.exportProfile(this.profile().id)) ?? '');
  }

  protected async copy(codeBox: HTMLTextAreaElement): Promise<void> {
    try {
      await navigator.clipboard.writeText(this.code());
      this.notifications.success('The code is on your clipboard.');
      this.closed.emit();
    } catch {
      codeBox.focus();
      this.notifications.error('The clipboard is not available. Copy the selected code yourself.');
    }
  }

  protected async saveFile(): Promise<void> {
    const { id, name } = this.profile();
    const path = await this.dialogs.saveSharedProfile(profileFileName(name));
    if (path && (await this.store.saveProfileFile(id, path))) {
      this.notifications.success(`Saved as ${path}`);
      this.closed.emit();
    }
  }
}
