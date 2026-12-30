import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  OnInit,
  computed,
  inject,
  output,
  signal,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { DeployPreview } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { pluralise } from './display-format';
import { IconComponent } from './icon.component';
import { RESHADE_PAGE, describeReshadeProblem } from './launch-readiness';
import { ModalDialogComponent } from './modal-dialog.component';

/** Works out what the next modded launch would change, without changing it. */
@Component({
  selector: 'app-deploy-preview-dialog',
  imports: [DecodeEntitiesPipe, IconComponent, ModalDialogComponent],
  template: `
    <app-modal-dialog title="Conflict check" size="wide" (closed)="closed.emit()">
      @if (preview(); as result) {
        <p>
          {{ summary() }}
        </p>

        @if (result.warnings.length || reshadeProblem()) {
          <h3 class="mt-4 font-semibold">Warnings</h3>
          <ul class="mt-1 grid gap-1">
            @if (reshadeProblem(); as problem) {
              <li class="flex items-start gap-2 text-sm">
                <app-icon class="mt-0.5 text-warning" name="alert" />
                <span class="min-w-0 break-words">
                  {{ problem }}
                  <button type="button" class="link" (click)="store.openUrl(reshadePage)">
                    Open reshade.me
                  </button>
                </span>
              </li>
            }
            @for (warning of result.warnings; track $index) {
              <li class="flex items-start gap-2 text-sm">
                <app-icon class="mt-0.5 text-warning" name="alert" />
                <span class="min-w-0 break-words">{{ warning | decodeEntities }}</span>
              </li>
            }
          </ul>
        }

        @if (result.notes.length) {
          <h3 class="mt-4 font-semibold">Solved by SnowMan</h3>
          <ul class="mt-1 grid gap-1">
            @for (note of result.notes; track $index) {
              <li class="flex items-start gap-2 text-sm">
                <app-icon class="mt-0.5 text-success" name="check" />
                <span class="min-w-0 break-words">{{ note | decodeEntities }}</span>
              </li>
            }
          </ul>
        }

        <h3 class="mt-4 font-semibold">Conflicts</h3>
        @if (result.conflicts.length) {
          <ul class="mt-1 divide-y divide-base-300">
            @for (conflict of result.conflicts; track conflict.target) {
              <li class="grid gap-1 py-3">
                <span class="break-all font-mono text-xs">{{ conflict.target }}</span>
                <span class="text-sm">
                  @for (name of conflict.mods; track $index; let isLast = $last) {
                    <span [class.font-semibold]="isLast">{{ name | decodeEntities }}</span>
                    @if (!isLast) {
                      <span aria-hidden="true"> → </span>
                    }
                  }
                </span>
                <span class="flex items-center gap-1.5 text-sm">
                  @if (conflict.merged) {
                    <app-icon class="text-success" name="check" />
                    Merged: every mod’s edits are kept.
                  } @else {
                    <app-icon class="text-warning" name="alert" />
                    {{ conflict.mods.at(-1) ?? '' | decodeEntities }} wins. Move another mod below
                    it to change that.
                  }
                </span>
              </li>
            }
          </ul>
        } @else {
          <p class="mt-1 flex items-center gap-2 text-sm">
            <app-icon class="text-success" name="check" />
            {{
              result.notes.length
                ? 'Nothing else needs your attention.'
                : 'No two active mods change the same file.'
            }}
          </p>
        }
      } @else {
        <p class="flex items-center gap-2 py-6" role="status">
          <span class="loading loading-spinner loading-sm text-primary" aria-hidden="true"></span>
          Comparing the active mods with the files of {{ store.activeGame() }}…
        </p>
      }
      <button dialogActions type="button" class="btn btn-primary btn-sm" (click)="closed.emit()">
        Close
      </button>
    </app-modal-dialog>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DeployPreviewDialogComponent implements OnInit {
  readonly closed = output<void>();

  protected readonly store = inject(AppStateStore);
  protected readonly preview = signal<DeployPreview | null>(null);
  protected readonly summary = computed(() => {
    const preview = this.preview();
    const files = pluralise(preview?.files ?? 0, 'file');
    const paks = preview?.paks.length ? ` in ${preview.paks.join(', ')}` : '';
    return `Start modded would change ${files} of ${this.store.activeGame()}${paks}.`;
  });
  protected readonly reshadePage = RESHADE_PAGE;
  protected readonly reshadeProblem = computed(() => {
    const problem = this.store.state()?.reshadeProblem;
    return problem ? describeReshadeProblem(problem) : '';
  });
  private isOpen = true;

  constructor() {
    inject(DestroyRef).onDestroy(() => (this.isOpen = false));
  }

  async ngOnInit(): Promise<void> {
    const preview = await this.store.previewDeploy();
    if (preview) {
      this.preview.set(preview);
    } else if (this.isOpen) {
      // The notification says why it failed.
      this.closed.emit();
    }
  }
}
