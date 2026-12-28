import { ChangeDetectionStrategy, Component, computed, input, signal } from '@angular/core';
import { IconComponent } from './icon.component';

/** A mod's picture, or a placeholder when it has none or it fails to load. Size it on the host. */
@Component({
  selector: 'app-mod-thumbnail',
  imports: [IconComponent],
  template: `
    @if (isShown()) {
      <img
        class="size-full object-cover"
        alt=""
        loading="lazy"
        referrerpolicy="no-referrer"
        [src]="url()"
        (error)="failedUrl.set(url())"
      />
    } @else {
      <app-icon class="size-6 opacity-40" name="package" />
    }
  `,
  host: { class: 'grid shrink-0 place-items-center overflow-hidden bg-base-300' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ModThumbnailComponent {
  readonly url = input.required<string>();
  protected readonly failedUrl = signal('');
  protected readonly isShown = computed(() => !!this.url() && this.failedUrl() !== this.url());
}
