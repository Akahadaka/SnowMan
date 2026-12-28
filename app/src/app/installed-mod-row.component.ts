import { CdkDragHandle } from '@angular/cdk/drag-drop';
import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  inject,
  input,
  model,
  output,
  viewChild,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import { describeOptions, hasNothingSelected } from './component-selection';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { STRATEGY_LABELS, describeTask, describeVersion } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { IconComponent } from './icon.component';
import { InstalledModDetailsComponent } from './installed-mod-details.component';
import {
  isInOtherProfiles,
  isLastUse,
  listPinnedVersions,
  type InstalledMod,
} from './installed-mods';
import { ModThumbnailComponent } from './mod-thumbnail.component';
import { PromptDialogService } from './prompt-dialog.service';

@Component({
  selector: 'app-installed-mod-row',
  imports: [
    CdkDragHandle,
    DecodeEntitiesPipe,
    IconComponent,
    InstalledModDetailsComponent,
    ModThumbnailComponent,
  ],
  templateUrl: './installed-mod-row.component.html',
  host: { class: 'block rounded-lg border border-base-300' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class InstalledModRowComponent {
  readonly item = input.required<InstalledMod>();
  readonly canMoveUp = input.required<boolean>();
  readonly canMoveDown = input.required<boolean>();
  /** Set by the page, which keeps one row open at a time. */
  readonly isExpanded = model.required<boolean>();
  /** -1 for one place up, 1 for one place down. */
  readonly moved = output<-1 | 1>();

  protected readonly store = inject(AppStateStore);
  private readonly prompts = inject(PromptDialogService);
  private readonly injector = inject(Injector);
  private readonly upButton = viewChild.required<ElementRef<HTMLButtonElement>>('up');
  private readonly downButton = viewChild.required<ElementRef<HTMLButtonElement>>('down');

  protected readonly name = computed(() => decodeHtmlEntities(this.item().mod.name));
  protected readonly strategyLabel = computed(() => STRATEGY_LABELS[this.item().mod.plan.strategy]);
  protected readonly isInstallable = computed(
    () => this.item().mod.plan.strategy !== 'unsupported',
  );
  /** Mods from a file have no other versions. */
  protected readonly canPin = computed(() => this.item().mod.modioId > 0);
  protected readonly pinHint = computed(() => {
    if (!this.item().pinned) {
      return 'Pin: keep this version, also when other profiles update';
    }
    return this.item().mod.updateAvailable
      ? 'Unpin. There is a newer version'
      : 'Unpin: keep this mod up to date';
  });
  protected readonly options = computed(() =>
    describeOptions(this.item().mod.plan, this.item().selected),
  );
  protected readonly isBusy = computed(() => this.store.isPending(this.item().key));
  protected readonly taskText = computed(() => {
    const task = this.store.tasks().get(this.item().key);
    return task ? describeTask(task) : '';
  });
  protected readonly notice = computed(() => {
    const { mod, selected } = this.item();
    if (hasNothingSelected(mod.plan, selected)) {
      return 'Every part of this mod is off. Open it to choose what to use.';
    }
    const [first, ...others] = mod.plan.warnings;
    return first && others.length ? `${first} (and ${others.length} more)` : (first ?? '');
  });

  /** The checkbox follows the store, so a refused change never leaves it showing the wrong state. */
  protected toggle(checkbox: HTMLInputElement): void {
    const isEnabled = checkbox.checked;
    checkbox.checked = this.item().enabled;
    void this.store.setModEnabled(this.item().key, isEnabled);
  }

  protected move(direction: -1 | 1): void {
    this.moved.emit(direction);
    // Moving the row in the page drops its focus; give it back so the user can keep going.
    afterNextRender(
      () => {
        const [same, opposite] =
          direction < 0
            ? [this.upButton().nativeElement, this.downButton().nativeElement]
            : [this.downButton().nativeElement, this.upButton().nativeElement];
        (same.disabled ? opposite : same).focus();
      },
      { injector: this.injector },
    );
  }

  protected update(): void {
    void this.store.installMod(this.item().mod.modioId);
  }

  protected togglePin(): void {
    const { key, pinned } = this.item();
    void this.store.setModPinned(key, !pinned);
  }

  protected async uninstall(): Promise<void> {
    const item = this.item();
    const state = this.store.state();
    if (!state) {
      return;
    }
    const recovery = this.describeRecovery(item);

    if (!isInOtherProfiles(state, state.activeProfileId, item.key)) {
      const isConfirmed = await this.prompts.confirm({
        title: `Uninstall ${this.name()}?`,
        message: `This deletes it from your PC. ${recovery}`,
        confirmLabel: 'Uninstall',
        isDangerous: true,
      });
      if (isConfirmed) {
        await this.store.removeMod(item.key, true);
      }
      return;
    }

    const pins = listPinnedVersions(state, item.key).map(
      ({ mod, profileNames }) =>
        `${describeVersion(mod.version)} (${profileNames.map((name) => `“${name}”`).join(', ')})`,
    );
    const isLost = item.pinned && isLastUse(state, state.activeProfileId, item);
    const paragraphs = [
      'Your other profiles have this mod too. Remove it from this profile only, or uninstall it everywhere, in every version?',
      isLost ? 'Either way, the version pinned here is deleted: no other profile uses it.' : '',
      pins.length
        ? `Uninstalling it everywhere also deletes what is pinned: ${pins.join(', ')}. What the author has removed from mod.io cannot be downloaded again.`
        : '',
      item.mod.modioId > 0 ? '' : recovery,
    ];
    const answer = await this.prompts.choose({
      title: `Remove ${this.name()}?`,
      message: paragraphs.filter(Boolean).join('\n\n'),
      confirmLabel: 'Remove from this profile',
      alternativeLabel: 'Uninstall everywhere',
    });
    if (answer) {
      await this.store.removeMod(item.key, answer === 'alternative');
    }
  }

  private describeRecovery({ mod, pinned }: InstalledMod): string {
    if (mod.modioId <= 0) {
      return 'It was imported from your computer, so you need the original file to get it back.';
    }
    return pinned
      ? `If the author has removed ${describeVersion(mod.version)} from mod.io, you cannot get it back.`
      : 'You can install it again from the Online page.';
  }
}
