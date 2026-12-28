import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { AppStateStore } from './app-state.store';
import type { LaunchMode, Settings, StoreId } from './backend.types';
import { DIALOGS } from './dialog.bridge';
import { GameFinderComponent } from './game-finder.component';
import { IconComponent } from './icon.component';
import { ModioAccountPanelComponent } from './modio-account-panel.component';
import { NotificationStore } from './notification.store';
import { PathFieldComponent } from './path-field.component';
import { STORE_NAMES, guessStore, settingsForStore } from './store-guess';

@Component({
  selector: 'app-settings-page',
  imports: [GameFinderComponent, IconComponent, ModioAccountPanelComponent, PathFieldComponent],
  templateUrl: './settings-page.component.html',
  host: { class: 'flex h-full flex-col' },
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SettingsPageComponent {
  protected readonly store = inject(AppStateStore);
  private readonly dialogs = inject(DIALOGS);
  private readonly notifications = inject(NotificationStore);

  protected readonly settings = computed(() => this.store.state()?.settings);
  protected readonly gameProblem = computed(() => {
    const state = this.store.state();
    return state && !state.gameReady
      ? state.gameProblem || 'SnowRunner was not found in this folder.'
      : '';
  });

  /** What looking for the game in the chosen store came to. */
  protected readonly storeNote = signal('');

  protected setInstallPath(installPath: string): void {
    this.storeNote.set('');
    const store = guessStore(installPath);
    // Many paths say nothing about the store. The user's own choice then stays.
    void this.save(store === 'other' ? { installPath } : { installPath, store });
  }

  /** Looks for the copy of the game from that store, and takes over its folders. */
  protected async setStore(select: HTMLSelectElement): Promise<void> {
    const store = select.value as StoreId;
    this.storeNote.set('');
    const patch = store === 'other' ? { store } : await this.findGame(store);
    if (select.value !== store) {
      // The arrow keys pass every store on the way. Only the last one counts.
      return;
    }
    if (!(await this.save(patch))) {
      select.value = this.settings()?.store ?? select.value;
      this.storeNote.set('');
      return;
    }
    if (store !== 'other') {
      this.storeNote.set(
        'installPath' in patch
          ? `Found SnowRunner in ${patch.installPath}.`
          : `SnowRunner was not found on ${STORE_NAMES[store]}. Choose its folder below.`,
      );
    }
  }

  private async findGame(store: StoreId): Promise<Partial<Settings>> {
    this.storeNote.set('Looking for SnowRunner…');
    const games = await this.store.detectGames();
    const state = this.store.state();
    const game =
      state && settingsForStore(store, games ?? [], state.settings, !!state.modsPathProblem);
    return game ?? { store };
  }

  protected async setLaunchMode(launchMode: LaunchMode, choices: HTMLElement): Promise<void> {
    if (!(await this.save({ launchMode }))) {
      for (const radio of choices.querySelectorAll('input')) {
        radio.checked = radio.value === this.settings()?.launchMode;
      }
    }
  }

  /** The switch follows the store, so a refused change never leaves it showing the wrong state. */
  protected toggle(setting: 'smartMerge' | 'backupSaves', checkbox: HTMLInputElement): void {
    const isOn = checkbox.checked;
    checkbox.checked = !isOn;
    void this.save({ [setting]: isOn });
  }

  protected async browseInstallPath(): Promise<void> {
    const path = await this.dialogs.pickFolder(
      'Choose the SnowRunner folder',
      this.settings()?.installPath,
    );
    if (path) {
      this.setInstallPath(path);
    }
  }

  protected async browseModsPath(): Promise<void> {
    const modsPath = await this.dialogs.pickFolder(
      'Choose the folder for mod.io mods',
      this.settings()?.modsPath,
    );
    if (modsPath) {
      await this.save({ modsPath });
    }
  }

  protected async browseProfileConfig(): Promise<void> {
    const profileConfigPath = await this.dialogs.pickProfileConfig(
      this.settings()?.profileConfigPath,
    );
    if (profileConfigPath) {
      await this.save({ profileConfigPath });
    }
  }

  protected async save(patch: Partial<Settings>): Promise<boolean> {
    const isSaved = await this.store.updateSettings(patch);
    if (isSaved) {
      this.notifications.success('Settings saved.');
    }
    return isSaved;
  }
}
