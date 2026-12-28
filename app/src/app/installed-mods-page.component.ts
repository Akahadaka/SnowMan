import { CdkDrag, CdkDragDrop, CdkDropList } from '@angular/cdk/drag-drop';
import { CdkMenu, CdkMenuItem, CdkMenuTrigger } from '@angular/cdk/menu';
import { CdkScrollable } from '@angular/cdk/scrolling';
import {
  ChangeDetectionStrategy,
  Component,
  Injector,
  afterNextRender,
  computed,
  inject,
  signal,
} from '@angular/core';
import { RouterLink } from '@angular/router';
import { AppStateStore } from './app-state.store';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { DeployPreviewDialogComponent } from './deploy-preview-dialog.component';
import { DIALOGS } from './dialog.bridge';
import { pluralise } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { IconComponent } from './icon.component';
import { InstalledModRowComponent } from './installed-mod-row.component';
import { filterInstalledMods, type InstalledFilter } from './installed-mods';
import { resolveLoadOrderIndex } from './load-order';
import { NotificationStore } from './notification.store';
import { PromptDialogService } from './prompt-dialog.service';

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
  private readonly prompts = inject(PromptDialogService);
  private readonly injector = inject(Injector);

  protected readonly filterText = signal('');
  protected readonly filterStatus = signal<InstalledFilter>('all');
  /** An open mod fills most of the window, so opening one closes the other. */
  protected readonly expandedKey = signal<string | null>(null);
  protected readonly isPreviewOpen = signal(false);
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

  protected setExpanded(key: string | null, row: HTMLElement, scroller: HTMLElement): void {
    const top = row.getBoundingClientRect().top;
    this.expandedKey.set(key);
    // Closing a mod higher up moves this row; scroll along so that it stays under the pointer.
    afterNextRender(
      () => scroller.scrollBy({ top: row.getBoundingClientRect().top - top, behavior: 'instant' }),
      { injector: this.injector },
    );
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

  protected importFromGame(): void {
    void this.store.importGameMods();
  }

  protected updateAll(): void {
    void this.store.updateAllMods();
  }

  private async importFrom(path: string | null): Promise<void> {
    if (!path) {
      return;
    }
    const existing = await this.store.findLocalMod(path);
    const answer = existing ? await this.askToReplace(existing) : 'alternative';
    if (answer && (await this.store.importLocalMod(path, answer === 'confirm'))) {
      this.notifications.success('Mod imported.');
    }
  }

  private askToReplace(name: string) {
    return this.prompts.choose({
      title: `You already have “${name}”`,
      message: 'Is this a new version of it, or a different mod with the same name?',
      confirmLabel: 'Replace the old version',
      alternativeLabel: 'Keep both',
    });
  }
}
