import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  input,
  signal,
} from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { PlanComponent } from './backend.types';
import {
  groupComponents,
  hasOptions,
  isDefaultSelection,
  resolveSelection,
  withAddon,
  withVariant,
} from './component-selection';
import { DecodeEntitiesPipe } from './decode-entities.pipe';
import { STRATEGY_LABELS, formatBytes, formatUnixDate, pluralise } from './display-format';
import { IconComponent } from './icon.component';
import type { InstalledMod } from './installed-mods';
import { ModPageDialogComponent } from './mod-page-dialog.component';
import { ModVersionsDialogComponent } from './mod-versions-dialog.component';
import { OptionNotesComponent } from './option-notes.component';

/** From here on the readme fits next to the options. The window opens 1200 pixels wide. */
const WIDE_WINDOW = '(min-width: 1150px)';

/** The expanded part of an installed mod: what it installs, its options and its readme. */
@Component({
  selector: 'app-installed-mod-details',
  imports: [
    DecodeEntitiesPipe,
    IconComponent,
    ModPageDialogComponent,
    ModVersionsDialogComponent,
    OptionNotesComponent,
  ],
  templateUrl: './installed-mod-details.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class InstalledModDetailsComponent {
  readonly item = input.required<InstalledMod>();

  protected readonly store = inject(AppStateStore);
  protected readonly isChoosingVersion = signal(false);
  protected readonly isEditingPage = signal(false);
  protected readonly plan = computed(() => this.item().mod.plan);
  protected readonly groups = computed(() => groupComponents(this.plan()));
  protected readonly selected = computed(
    () => new Set(resolveSelection(this.plan(), this.item().selected)),
  );
  protected readonly hasOptions = computed(() => hasOptions(this.plan()));
  /** Nobody has chosen anything yet, so the row still points at the options. */
  protected readonly isUntouched = computed(
    () => this.hasOptions() && this.item().selected === null,
  );
  private readonly isWide = signal(false);
  /** Without options there is nothing to compare the readme with, so it stays below. */
  protected readonly isBeside = computed(
    () => this.isWide() && this.hasOptions() && !!this.plan().readme,
  );
  protected readonly isDefault = computed(() =>
    isDefaultSelection(this.plan(), this.item().selected),
  );
  protected readonly facts = computed(() => {
    const { sizeBytes, installedAt } = this.item().mod;
    const installed = formatUnixDate(Date.parse(installedAt) / 1000 || 0);
    return [formatBytes(sizeBytes), installed && `installed ${installed}`]
      .filter(Boolean)
      .join(' · ');
  });

  constructor() {
    const wide = window.matchMedia(WIDE_WINDOW);
    const follow = () => this.isWide.set(wide.matches);
    follow();
    wide.addEventListener('change', follow);
    inject(DestroyRef).onDestroy(() => wide.removeEventListener('change', follow));
  }

  protected describe(component: PlanComponent): string {
    const files = pluralise(component.fileCount, 'file');
    const targets = component.targets.length ? ` in ${component.targets.join(', ')}` : '';
    return `${STRATEGY_LABELS[component.strategy]}: ${files}${targets}`;
  }

  protected toggleAddon(checkbox: HTMLInputElement, id: string): void {
    const isOn = checkbox.checked;
    this.restoreInputs(checkbox);
    this.save(withAddon(this.plan(), this.item().selected, id, isOn));
  }

  protected chooseVariant(radio: HTMLInputElement, id: string): void {
    this.restoreInputs(radio);
    this.save(withVariant(this.plan(), this.item().selected, id));
  }

  /** Saves them as a choice of the user, which ends the reminder on the row. */
  protected saveDefaults(): void {
    this.save(resolveSelection(this.plan(), null));
  }

  protected save(selected: string[] | null): void {
    void this.store.setModSelection(this.item().key, selected);
  }

  /** The inputs follow the store, so a refused change never leaves them showing the wrong state. */
  private restoreInputs(changed: HTMLInputElement): void {
    const inputs = changed.closest('fieldset')?.querySelectorAll('input') ?? [];
    for (const input of inputs) {
      input.checked = this.selected().has(input.value);
    }
  }
}
