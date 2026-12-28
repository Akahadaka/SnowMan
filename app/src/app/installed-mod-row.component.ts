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
import { STRATEGY_LABELS, describeTask } from './display-format';
import { decodeHtmlEntities } from './html-entities';
import { IconComponent } from './icon.component';
import { InstalledModDetailsComponent } from './installed-mod-details.component';
import type { InstalledMod } from './installed-mods';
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

  protected async uninstall(): Promise<void> {
    const isConfirmed = await this.prompts.confirm({
      title: `Uninstall ${this.name()}?`,
      message:
        'This removes it from every profile. To keep it for others, switch it off instead. ' +
        (this.item().mod.modioId > 0
          ? 'You can install it again from the Online page.'
          : 'It was imported from your computer, so you need the original file to get it back.'),
      confirmLabel: 'Uninstall',
      isDangerous: true,
    });
    if (isConfirmed) {
      await this.store.removeMod(this.item().key);
    }
  }
}
