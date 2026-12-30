import { ChangeDetectionStrategy, Component, computed, input, output } from '@angular/core';
import type { ImportResult } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import {
  describeMissingFile,
  describeOtherFile,
  isRecognisable,
  summariseImport,
} from './files-by-hand';
import { IconComponent } from './icon.component';
import { ModalDialogComponent } from './modal-dialog.component';
import { NexusLinkComponent } from './nexus-link.component';

/** Lists what an import or a bulk update did, failures first. */
@Component({
  selector: 'app-import-result-dialog',
  imports: [DecodeEntitiesPipe, IconComponent, ModalDialogComponent, NexusLinkComponent],
  template: `
    <app-modal-dialog [title]="title()" (closed)="closed.emit()">
      <p>{{ summary() }}</p>
      @if (result().failed.length) {
        <h3 class="mt-4 font-semibold">Failed</h3>
        <ul class="mt-1 grid gap-2">
          @for (failure of result().failed; track $index) {
            <li class="flex items-start gap-2 text-sm">
              <app-icon class="mt-0.5 text-error" name="alert" />
              <span class="min-w-0 break-words">
                <strong>{{ failure.name | decodeEntities }}</strong
                >: {{ failure.error }}
              </span>
            </li>
          }
        </ul>
      }
      @if (result().toFetch.length) {
        <h3 class="mt-4 font-semibold">To fetch by hand</h3>
        <ul class="mt-1 grid gap-2">
          @for (file of result().toFetch; track $index) {
            <li class="flex items-start gap-2 text-sm">
              <app-icon class="mt-0.5 text-warning" name="download" />
              <span class="min-w-0 break-words">
                <strong>{{ file.name | decodeEntities }}</strong>
                {{ describeMissingFile(file) }}
                <app-nexus-link [page]="file.page" [name]="file.name" />
              </span>
            </li>
          }
        </ul>
        @if (isCodeNeeded()) {
          <p class="mt-2 text-sm">
            Keep the code. When you have imported the missing mods that SnowMan can recognise,
            import it again. If SnowMan does not offer to update this profile, make a new one and
            delete this one.
          </p>
        }
      }
      @if (result().toCompare.length) {
        <h3 class="mt-4 font-semibold">Maybe another file</h3>
        <ul class="mt-1 grid gap-2">
          @for (file of result().toCompare; track $index) {
            <li class="flex items-start gap-2 text-sm">
              <app-icon class="mt-0.5 text-warning" name="info" />
              <span class="min-w-0 break-words">
                {{ describeOtherFile(file) }}
                <app-nexus-link [page]="file.page" [name]="file.name" />
              </span>
            </li>
          }
        </ul>
      }
      @if (result().notes.length) {
        <h3 class="mt-4 font-semibold">Good to know</h3>
        <ul class="mt-1 grid gap-2">
          @for (note of result().notes; track $index) {
            <li class="flex items-start gap-2 text-sm">
              <app-icon class="mt-0.5 text-warning" name="info" />
              <span class="min-w-0 break-words">{{ note | decodeEntities }}</span>
            </li>
          }
        </ul>
      }
      @if (result().leftOff.length) {
        <h3 class="mt-4 font-semibold">Installed but switched off</h3>
        <p class="text-sm">
          They add program code, replace a complete game file, or do not fit your version of the
          game. The mod's own entry says which. Turn them on yourself if you trust them.
        </p>
        <ul class="mt-1 grid gap-1">
          @for (name of result().leftOff; track $index) {
            <li class="flex items-start gap-2 text-sm">
              <app-icon class="mt-0.5 text-warning" name="alert" />
              <span class="min-w-0 break-words">{{ name | decodeEntities }}</span>
            </li>
          }
        </ul>
      }
      @if (result().removed.length) {
        <h3 class="mt-4 font-semibold">Taken out of the profile</h3>
        <ul class="mt-1 grid gap-1">
          @for (name of result().removed; track $index) {
            <li class="flex items-start gap-2 text-sm">
              <app-icon class="mt-0.5" name="trash" />
              <span class="min-w-0 break-words">{{ name | decodeEntities }}</span>
            </li>
          }
        </ul>
      }
      @if (result().installed.length) {
        <h3 class="mt-4 font-semibold">Done</h3>
        <ul class="mt-1 grid gap-1">
          @for (name of result().installed; track $index) {
            <li class="flex items-start gap-2 text-sm">
              <app-icon class="mt-0.5 text-success" name="check" />
              <span class="min-w-0 break-words">{{ name | decodeEntities }}</span>
            </li>
          }
        </ul>
      }
      <button dialogActions type="button" class="btn btn-primary btn-sm" (click)="closed.emit()">
        Close
      </button>
    </app-modal-dialog>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ImportResultDialogComponent {
  readonly title = input.required<string>();
  readonly result = input.required<ImportResult>();
  readonly closed = output<void>();

  protected readonly describeMissingFile = describeMissingFile;
  protected readonly describeOtherFile = describeOtherFile;
  /** Whether importing the code again would find more mods. */
  protected readonly isCodeNeeded = computed(() => this.result().toFetch.some(isRecognisable));
  protected readonly summary = computed(() => summariseImport(this.result()));
}
