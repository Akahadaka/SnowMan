import { ChangeDetectionStrategy, Component, inject, input } from '@angular/core';
import { AppStateStore } from './app-state.store';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { IconComponent } from './icon.component';

/** Opens a mod's page on Nexus Mods in the browser. Shows nothing for a mod without one. */
@Component({
  selector: 'app-nexus-link',
  imports: [DecodeEntitiesPipe, IconComponent],
  template: `
    @if (page()) {
      <button
        type="button"
        class="link inline-flex items-center gap-1 text-xs"
        [attr.aria-label]="'Get ' + (name() | decodeEntities) + ' on Nexus Mods'"
        (click)="store.openUrl(page())"
      >
        <app-icon class="size-3" name="external" /> Get it on Nexus Mods
      </button>
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class NexusLinkComponent {
  readonly page = input.required<string>();
  /** The name of the mod, to tell several links apart. */
  readonly name = input.required<string>();

  protected readonly store = inject(AppStateStore);
}
