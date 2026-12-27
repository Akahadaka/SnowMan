import { ChangeDetectionStrategy, Component } from '@angular/core';
import { RouterOutlet } from '@angular/router';
import { AppSidebarComponent } from './app-sidebar.component';

/** The frame around every page. Each page scrolls its own content. */
@Component({
  selector: 'app-shell',
  imports: [AppSidebarComponent, RouterOutlet],
  template: `
    <div
      class="grid h-full grid-cols-[248px_minmax(0,1fr)] overflow-hidden max-[1000px]:grid-cols-[216px_minmax(0,1fr)]"
    >
      <app-sidebar class="min-h-0" />
      <main class="min-h-0 min-w-0 overflow-hidden"><router-outlet /></main>
    </div>
  `,
  host: { class: 'block h-full' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AppShellComponent {}
