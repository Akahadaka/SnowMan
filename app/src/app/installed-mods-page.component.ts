import { CdkDrag, CdkDragDrop, CdkDropList } from '@angular/cdk/drag-drop';
import { CdkMenu, CdkMenuItem, CdkMenuTrigger } from '@angular/cdk/menu';
import { CdkScrollable } from '@angular/cdk/scrolling';
import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { AppStateStore } from './app-state.store';
import type { ImportResult } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { DeployPreviewDialogComponent } from './deploy-preview-dialog.component';
import { DIALOGS } from './dialog.bridge';
import { pluralise } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { IconComponent } from './icon.component';
import { ImportResultDialogComponent } from './import-result-dialog.component';
import { InstalledModRowComponent } from './installed-mod-row.component';
import { filterInstalledMods, type InstalledFilter } from './installed-mods';
import { resolveLoadOrderIndex } from './load-order';
import { NotificationStore } from './notification.store';

@Component({
  selector: 'app-installed-mods-page',
  imports: [
    DecodeEntitiesPipe,
    CdkDrag,
    CdkDropList,
    CdkMenu,
    CdkMenuItem,
    CdkMenuTrigger,
    CdkScrollable,
    DeployPreviewDialogComponent,
    IconComponent,
    ImportResultDialogComponent,
    InstalledModRowComponent,
    RouterLink,
  ],
  templateUrl: './installed-mods-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class InstalledModsPageComponent {
  protected readonly store = inject(AppStateStore);
  private readonly dialogs = inject(DIALOGS);
  private readonly notifications = inject(NotificationStore);

  protected readonly filterText = signal('');
  protected readonly filterStatus = signal<InstalledFilter>('all');
  protected readonly isPreviewOpen = signal(false);
  protected readonly report = signal<{ title: string; result: ImportResult } | null>(null);
  protected readonly announcement = signal('');

  protected readonly visibleMods = computed(() =>
    filterInstalledMods(this.store.installedMods(), this.filterText(), this.filterStatus()),
  );
  protected readonly summary = computed(() => {
    const mods = this.store.installedMods();
    const enabled = mods.filter((mod) => mod.enabled).length;
    return `${this.store.activeProfile()?.name ?? ''}: ${pluralise(mods.length, 'mod')}, ${enabled} enabled`;
  });
  protected readonly isImporting = computed(
    () => this.store.isPending('import_local') || this.store.isPending('import_game_mods'),
  );
  protected readonly isUpdating = computed(() => this.store.isPending('update_all'));

  protected setStatus(value: string): void {
    this.filterStatus.set(value as InstalledFilter);
  }

  protected clearFilter(): void {
    this.filterText.set('');
    this.filterStatus.set('all');
  }

  protected drop(event: CdkDragDrop<unknown>): void {
    void this.move(event.previousIndex, event.currentIndex);
  }

  /** Both indexes count visible rows. */
  protected async move(fromIndex: number, toIndex: number): Promise<void> {
    const order = this.store.activeProfile()?.mods.map((mod) => mod.key) ?? [];
    const visible = this.visibleMods();
    const target = resolveLoadOrderIndex(
      order,
      visible.map((item) => item.key),
      fromIndex,
      toIndex,
    );
    if (target === null) {
      return;
    }

    const { key, mod } = visible[fromIndex];
    if (await this.store.moveMod(key, target)) {
      this.announcement.set(
        `${decodeHtmlEntities(mod.name)} is now number ${target + 1} of ${order.length}.`,
      );
    }
  }

  protected async importFile(): Promise<void> {
    await this.importFrom(await this.dialogs.pickModArchive());
  }

  protected async importFolder(): Promise<void> {
    await this.importFrom(await this.dialogs.pickFolder('Choose a folder that holds a mod'));
  }

  protected async importFromGame(): Promise<void> {
    this.showReport('Import mods from the game', await this.store.importGameMods());
  }

  protected async updateAll(): Promise<void> {
    this.showReport('Update all mods', await this.store.updateAllMods());
  }

  private async importFrom(path: string | null): Promise<void> {
    if (path && (await this.store.importLocalMod(path))) {
      this.notifications.success('Mod imported.');
    }
  }

  private showReport(title: string, result: ImportResult | null): void {
    if (result) {
      this.report.set({ title, result });
    }
  }
}
