import { ChangeDetectionStrategy, Component, computed, input, output } from '@angular/core';
import type { CatalogMod } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { formatBytes, formatCount, formatUnixDate } from './display-format';
import { IconComponent } from './icon.component';
import { ModInstallButtonComponent } from './mod-install-button.component';
import { ModThumbnailComponent } from './mod-thumbnail.component';

/** One search result. The whole card opens the details; the install button sits above that. */
@Component({
  selector: 'app-catalog-mod-card',
  imports: [DecodeEntitiesPipe, IconComponent, ModInstallButtonComponent, ModThumbnailComponent],
  template: `
    <article
      class="relative flex h-full flex-col overflow-hidden rounded-lg border border-base-300 bg-base-100 focus-within:border-primary hover:border-primary"
    >
      <app-mod-thumbnail class="h-32 w-full" [url]="mod().thumbnailUrl" />
      <div class="flex flex-1 flex-col gap-2 p-3">
        <div>
          <h2 class="font-semibold leading-snug">
            <button
              type="button"
              class="line-clamp-2 break-words text-left after:absolute after:inset-0"
              aria-haspopup="dialog"
              (click)="opened.emit()"
            >
              {{ mod().name | decodeEntities }}
            </button>
          </h2>
          <p class="truncate text-xs text-base-content/70">
            by {{ mod().author | decodeEntities }}
          </p>
        </div>
        <p class="line-clamp-2 break-words text-sm">{{ mod().summary | decodeEntities }}</p>
        <p class="truncate text-xs text-base-content/70" [title]="tagText()">{{ tagText() }}</p>
        <p class="mt-auto flex flex-wrap items-center gap-x-3 text-xs text-base-content/70">
          <span class="flex items-center gap-1">
            <app-icon class="size-3" name="download" /><span class="sr-only">Downloads: </span
            >{{ downloads() }}
          </span>
          <span>{{ size() }}</span>
          <span>{{ updated() }}</span>
        </p>
        <app-mod-install-button class="relative z-10 min-h-8" [mod]="mod()" />
      </div>
    </article>
  `,
  host: { class: 'block h-full' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CatalogModCardComponent {
  readonly mod = input.required<CatalogMod>();
  readonly opened = output<void>();

  protected readonly tagText = computed(() => this.mod().tags.join(' · '));
  protected readonly downloads = computed(() => formatCount(this.mod().downloads));
  protected readonly size = computed(() => formatBytes(this.mod().fileSize));
  protected readonly updated = computed(() => formatUnixDate(this.mod().dateUpdated));
}
