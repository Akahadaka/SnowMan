import { ChangeDetectionStrategy, Component, computed, inject, input, output } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { CatalogMod } from './backend.types';
import { CatalogStore } from './catalog.store';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { formatBytes, formatCount, formatUnixDate } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { IconComponent } from './icon.component';
import { ModInstallButtonComponent } from './mod-install-button.component';
import { ModThumbnailComponent } from './mod-thumbnail.component';
import { ModalDialogComponent } from './modal-dialog.component';

@Component({
  selector: 'app-catalog-mod-dialog',
  imports: [
    DecodeEntitiesPipe,
    IconComponent,
    ModInstallButtonComponent,
    ModThumbnailComponent,
    ModalDialogComponent,
  ],
  template: `
    <app-modal-dialog size="wide" [title]="name()" (closed)="closed.emit()">
      <div class="grid gap-5 min-[760px]:grid-cols-[minmax(0,1fr)_220px]">
        <div class="grid min-w-0 content-start gap-4">
          <app-mod-thumbnail
            class="aspect-video max-h-72 w-full rounded-lg"
            [url]="catalog.details()?.images?.[0] || mod().thumbnailUrl"
          />
          @if (catalog.details(); as details) {
            @if (details.images.length > 1) {
              <div
                class="flex gap-2 overflow-x-auto pb-1"
                role="group"
                aria-label="More pictures"
                tabindex="0"
              >
                @for (image of details.images.slice(1); track $index) {
                  <app-mod-thumbnail class="h-24 w-40 rounded" [url]="image" />
                }
              </div>
            }
            <p class="whitespace-pre-line break-words text-sm leading-relaxed">
              {{ details.description || mod().summary | decodeEntities }}
            </p>
          } @else {
            <p class="break-words text-sm">{{ mod().summary | decodeEntities }}</p>
            @if (catalog.detailsError(); as problem) {
              <p class="text-sm text-error" role="alert">
                {{ problem }}
                <button type="button" class="link" (click)="catalog.openDetails(mod())">
                  Try again
                </button>
              </p>
            } @else {
              <p class="flex items-center gap-2 text-sm" role="status">
                <span class="loading loading-spinner loading-sm" aria-hidden="true"></span>
                Loading the description…
              </p>
            }
          }
        </div>

        <aside class="grid content-start gap-4 text-sm">
          <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5">
            @for (fact of facts(); track fact.label) {
              <dt class="text-base-content/70">{{ fact.label }}</dt>
              <dd class="break-words">{{ fact.value }}</dd>
            }
          </dl>
          @if (mod().manual) {
            <p class="rounded bg-base-200 p-2 text-xs">
              The author describes manual installation steps. SnowMan does them for you.
            </p>
          }
          @if (dependencies().length) {
            <div>
              <h3 class="font-semibold">Needs these mods</h3>
              <ul class="mt-1 grid gap-1">
                @for (dependency of dependencies(); track dependency.modioId) {
                  <li class="flex items-start gap-1.5">
                    <app-icon
                      class="mt-0.5"
                      [class.text-success]="dependency.isInstalled"
                      [name]="dependency.isInstalled ? 'check' : 'plus'"
                    />
                    <span class="min-w-0 break-words">
                      {{ dependency.name | decodeEntities }}
                      <span class="sr-only">{{
                        dependency.isInstalled ? '(installed)' : '(not installed)'
                      }}</span>
                    </span>
                  </li>
                }
              </ul>
              <p class="mt-1 text-xs text-base-content/70">
                They are installed together with this mod.
              </p>
            </div>
          }
          @if (mod().profileUrl; as url) {
            <button
              type="button"
              class="btn btn-ghost btn-sm justify-self-start"
              (click)="store.openUrl(url)"
            >
              <app-icon name="external" /> View on mod.io
            </button>
          }
        </aside>
      </div>
      <app-mod-install-button dialogActions class="min-w-32 text-right" [mod]="mod()" />
    </app-modal-dialog>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CatalogModDialogComponent {
  readonly mod = input.required<CatalogMod>();
  readonly closed = output<void>();

  protected readonly store = inject(AppStateStore);
  protected readonly catalog = inject(CatalogStore);
  protected readonly name = computed(() => decodeHtmlEntities(this.mod().name));
  protected readonly facts = computed(() => {
    const mod = this.mod();
    return [
      { label: 'Author', value: decodeHtmlEntities(mod.author) },
      { label: 'Version', value: mod.version },
      { label: 'Size', value: formatBytes(mod.fileSize) },
      { label: 'Updated', value: formatUnixDate(mod.dateUpdated) },
      { label: 'Downloads', value: formatCount(mod.downloads) },
      { label: 'Tags', value: mod.tags.join(', ') },
    ].filter((fact) => fact.value);
  });
  protected readonly dependencies = computed(() => {
    const installed = this.store.installedByModioId();
    return (this.catalog.details()?.dependencies ?? []).map((dependency) => ({
      ...dependency,
      isInstalled: installed.has(dependency.modioId),
    }));
  });
}
