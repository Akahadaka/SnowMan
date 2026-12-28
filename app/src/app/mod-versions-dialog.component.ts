import {
  ChangeDetectionStrategy,
  Component,
  OnInit,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { ModVersion, ModVersions } from './backend.types';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { describeTask, describeVersion, formatBytes, formatUnixDate } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { IconComponent } from './icon.component';
import { isLastUse, type InstalledMod } from './installed-mods';
import { ModalDialogComponent } from './modal-dialog.component';
import { NotificationStore } from './notification.store';
import { PromptDialogService } from './prompt-dialog.service';

/** Lists the versions of a mod and changes the active profile to one of them. */
@Component({
  selector: 'app-mod-versions-dialog',
  imports: [DecodeEntitiesPipe, IconComponent, ModalDialogComponent],
  templateUrl: './mod-versions-dialog.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ModVersionsDialogComponent implements OnInit {
  readonly item = input.required<InstalledMod>();
  readonly closed = output<void>();

  protected readonly store = inject(AppStateStore);
  private readonly notifications = inject(NotificationStore);
  private readonly prompts = inject(PromptDialogService);

  protected readonly describeVersion = describeVersion;
  /** `null` while mod.io is being asked. */
  protected readonly list = signal<ModVersions | null>(null);
  protected readonly name = computed(() => decodeHtmlEntities(this.item().mod.name));
  protected readonly isBusy = computed(() => this.store.isPending(this.item().key));
  /** Also says why the last attempt failed. */
  protected readonly taskText = computed(() => {
    const task = this.store.tasks().get(this.item().key);
    return task ? describeTask(task) : '';
  });

  async ngOnInit(): Promise<void> {
    this.list.set(await this.store.listVersions(this.item().mod.modioId));
  }

  protected describe(version: ModVersion): string {
    return [
      formatUnixDate(version.dateAdded),
      version.fileSize > 0 ? formatBytes(version.fileSize) : '',
      version.isInstalled ? 'on this PC' : '',
    ]
      .filter(Boolean)
      .join(' · ');
  }

  /** An older version gets pinned, and the newest one ends that. The button says so. */
  protected actionFor(version: ModVersion): string {
    const { fileId, pinned } = this.item();
    if (version.fileId === fileId) {
      return 'Reinstall';
    }
    if (version.isNewest) {
      if (pinned) {
        return 'Use and unpin';
      }
      // Lower if the author has withdrawn the version in use.
      return version.fileId > fileId ? 'Update' : 'Use';
    }
    return pinned ? 'Use' : 'Use and pin';
  }

  protected async choose(version: ModVersion): Promise<void> {
    const item = this.item();
    const isChange = version.fileId !== item.fileId;
    if (isChange && !(await this.confirmLoss(item, version.isNewest))) {
      return;
    }
    const profileId = this.store.state()?.activeProfileId;
    if (await this.store.installVersion(item.mod.modioId, version)) {
      this.notifications.success(
        `${this.name()} ${this.describeOutcome(item, version, profileId)}`,
      );
      this.closed.emit();
    }
  }

  /** Reads the result from the profile: a pin set in the meantime wins, and some versions start off. */
  private describeOutcome(before: InstalledMod, version: ModVersion, profileId?: string): string {
    const now = this.store
      .state()
      ?.profiles.find((profile) => profile.id === profileId)
      ?.mods.find((mod) => mod.key === before.key);
    if (now && now.fileId !== version.fileId) {
      return 'stays at its version, because you pinned it.';
    }
    const outcome =
      version.fileId === before.fileId
        ? 'was reinstalled.'
        : `now uses ${describeVersion(version.version)}${now?.pinned ? ', pinned' : ''}.`;
    return before.enabled && now && !now.enabled
      ? `${outcome} It is switched off: see its row for the reason.`
      : outcome;
  }

  /** A pinned version may be gone from mod.io, so the last copy is not deleted without a word. */
  private async confirmLoss(item: InstalledMod, isUpdate: boolean): Promise<boolean> {
    const state = this.store.state();
    if (!state || !item.pinned || !isLastUse(state, state.activeProfileId, item, isUpdate)) {
      return true;
    }
    return this.prompts.confirm({
      title: `Give up ${describeVersion(item.mod.version)}?`,
      message:
        'You pinned it, and no other profile keeps it, so SnowMan deletes it from this PC. If the author has removed it from mod.io, you cannot get it back.',
      confirmLabel: 'Change version',
    });
  }
}
