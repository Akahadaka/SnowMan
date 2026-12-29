import { ChangeDetectionStrategy, Component, inject } from '@angular/core';
import { RouterOutlet } from '@angular/router';
import { AppSidebarComponent } from './app-sidebar.component';
import { AppStateStore } from './app-state.store';
import { ImportResultDialogComponent } from './import-result-dialog.component';
import { ProfileImportDialogComponent } from './profile-import-dialog.component';
import { UsageNoticeComponent } from './usage-notice.component';

/** The frame around every page. Each page scrolls its own content. */
@Component({
  selector: 'app-shell',
  imports: [
    AppSidebarComponent,
    ImportResultDialogComponent,
    ProfileImportDialogComponent,
    RouterOutlet,
    UsageNoticeComponent,
  ],
  template: `
    <div
      class="grid h-full grid-cols-[248px_minmax(0,1fr)] grid-rows-[minmax(0,1fr)_auto] overflow-hidden max-[1000px]:grid-cols-[216px_minmax(0,1fr)]"
    >
      <app-sidebar class="row-span-2 min-h-0" />
      <main class="min-h-0 min-w-0 overflow-hidden outline-none" tabindex="-1">
        <router-outlet />
      </main>
      <app-usage-notice class="min-w-0" />
    </div>
    @if (store.importRequest() !== null) {
      <app-profile-import-dialog />
    }
    @for (report of store.reports().slice(0, 1); track report) {
      <app-import-result-dialog
        [title]="report.title"
        [result]="report.result"
        (closed)="store.closeReport()"
      />
    }
  `,
  host: { class: 'block h-full' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AppShellComponent {
  protected readonly store = inject(AppStateStore);
}
